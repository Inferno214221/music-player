mod schema;
mod settings;

use std::{path::{Path, PathBuf}, time};

use diesel::prelude::*;
use diesel_migrations::{EmbeddedMigrations, embed_migrations};

use crate::{audio::Volume, library::Database, model::{ArcStr, Duration, TrackPath}, playlist::{PlaylistFile, PlaylistName}, query::QueryFile, queue::{Enqueue, Entry, Modifier, PlayReader, Queue, Slot}, storage::{self, Error}};

pub use settings::Settings;

/// How far playback is through the current track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub position: time::Duration,
    /// Whether this playthrough is in the history.
    pub recorded: bool,
}

/// A queue that was saved.
#[derive(Debug, Default)]
pub struct Saved {
    pub queue: Queue,
    pub progress: Progress,
    pub volume: Volume,
    /// Tracks that were left out, because they aren't in the library.
    pub missing: Vec<TrackPath>,
}

/// `state.sqlite`, which keeps the queue, playback position and volume.
pub struct State(SqliteConnection);

#[derive(HasQuery, Insertable)]
#[diesel(table_name = schema::queue_entry)]
struct EntryRow {
    entry: i32,
    kind: ArcStr,
    path: ArcStr,
    cursor: i32,
    /// Only for playlists.
    name: Option<ArcStr>,
}

impl EntryRow {
    fn new(entry: i32, saved: &Entry) -> Self {
        let mut item = saved.item();
        while let Enqueue::Modified(_, inner) = item {
            item = inner;
        }
        let (kind, path, name) = match item {
            Enqueue::Track(path) => ("track", path.as_str(), None),
            Enqueue::Album(dir) => ("album", dir.as_str(), None),
            Enqueue::Tracklist(path) => ("tracklist", path.as_str(), None),
            Enqueue::Artist(dir) => ("artist", dir.as_str(), None),
            Enqueue::List { file, name } => ("list", file.as_str(), Some(name)),
            Enqueue::Set { file, name } => ("set", file.as_str(), Some(name)),
            Enqueue::Query(file) => ("query", file.as_str(), None),
            Enqueue::Modified(..) => unreachable!("modifiers were unwrapped"),
        };
        EntryRow {
            entry,
            kind: kind.into(),
            path: path.into(),
            cursor: as_i32(saved.cursor()),
            name: name.map(|name| name.as_str().into()),
        }
    }

    fn item(&self) -> Result<Enqueue, Error> {
        let path = self.path.as_str();
        match self.kind.as_str() {
            "track" => Ok(Enqueue::Track(path.into())),
            "album" => Ok(Enqueue::Album(path.into())),
            "tracklist" => Ok(Enqueue::Tracklist(path.into())),
            "artist" => Ok(Enqueue::Artist(path.into())),
            "list" => self.playlist().map(|(file, name)| Enqueue::List { file, name }),
            "set" => self.playlist().map(|(file, name)| Enqueue::Set { file, name }),
            "query" => QueryFile::from_stem(path).map(Enqueue::Query).ok_or_else(|| Error::Unknown {
                what: "query file",
                value: path.to_owned(),
            }),
            other => Err(Error::Unknown { what: "kind of item", value: other.to_owned() }),
        }
    }

    /// The file and name of a playlist. Without a usable name, it is named after its file.
    fn playlist(&self) -> Result<(PlaylistFile, PlaylistName), Error> {
        let file = PlaylistFile::from_stem(&self.path).ok_or_else(|| Error::Unknown {
            what: "playlist file",
            value: self.path.to_string(),
        })?;
        let name = self.name.as_deref()
            .and_then(|name| PlaylistName::new(name).ok())
            .unwrap_or_else(|| file.fallback_name());
        Ok((file, name))
    }
}

impl Modifier {
    const fn saved_name(self) -> &'static str {
        match self {
            Modifier::Shuffled => "shuffled",
        }
    }

    fn from_saved_name(name: &str) -> Result<Self, Error> {
        match name {
            "shuffled" => Ok(Modifier::Shuffled),
            other => Err(Error::Unknown { what: "modifier", value: other.to_owned() }),
        }
    }
}

/// Only used for lengths of the queue, which are far smaller than the maximum.
fn as_i32(index: usize) -> i32 {
    i32::try_from(index).expect("the queue is too long to save")
}

fn as_usize(index: i32) -> usize {
    usize::try_from(index).unwrap_or(0)
}

impl State {
    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/state");

    pub fn open(data_dir: &Path) -> Result<Self, Error> {
        storage::connect_migrated(&Self::path(data_dir), Self::MIGRATIONS).map(State)
    }

    /// Where a library's state is, within its data directory.
    fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("state.sqlite")
    }

    /// Saves everything, in one transaction.
    pub fn save(&mut self, queue: &Queue, progress: Progress, volume: Volume) -> QueryResult<()> {
        self.0.transaction(|conn| {
            diesel::delete(schema::queue_track::table).execute(conn)?;
            diesel::delete(schema::queue_modifier::table).execute(conn)?;
            diesel::delete(schema::queue_entry::table).execute(conn)?;
            for (index, entry) in (0..).zip(queue.entries()) {
                Self::save_entry(conn, index, entry)?;
            }
            Self::save_playback(conn, queue, progress, volume)
        })
    }

    /// Saves only which track is current, how far through it playback is, and the volume. The
    /// entries must be those that were last saved.
    pub fn save_progress(
        &mut self,
        queue: &Queue,
        progress: Progress,
        volume: Volume,
    ) -> QueryResult<()> {
        self.0.transaction(|conn| Self::save_playback(conn, queue, progress, volume))
    }

    fn save_entry(conn: &mut SqliteConnection, index: i32, saved: &Entry) -> QueryResult<()> {
        use schema::{queue_entry, queue_modifier, queue_track};

        EntryRow::new(index, saved).insert_into(queue_entry::table).execute(conn)?;

        let mut modifiers = Vec::new();
        let mut item = saved.item();
        while let Enqueue::Modified(modifier, inner) = item {
            modifiers.push(modifier.saved_name());
            item = inner;
        }
        for (depth, name) in (0..).zip(modifiers.into_iter().rev()) {
            diesel::insert_into(queue_modifier::table)
                .values((
                    queue_modifier::entry.eq(index),
                    queue_modifier::depth.eq(depth),
                    queue_modifier::modifier.eq(name),
                ))
                .execute(conn)?;
        }
        for (position, track) in (0..).zip(saved.tracks()) {
            diesel::insert_into(queue_track::table)
                .values((
                    queue_track::entry.eq(index),
                    queue_track::position.eq(position),
                    queue_track::track_path.eq(track.path()),
                ))
                .execute(conn)?;
        }
        Ok(())
    }

    fn save_playback(
        conn: &mut SqliteConnection,
        queue: &Queue,
        progress: Progress,
        volume: Volume,
    ) -> QueryResult<()> {
        use schema::{playback, queue_entry};

        let index = queue.current_index().map(as_i32);
        diesel::update(playback::table)
            .set((
                playback::entry.eq(index),
                playback::position_ms.eq(Duration::from(progress.position)),
                playback::recorded.eq(progress.recorded),
                playback::volume.eq(volume.position()),
            ))
            .execute(conn)?;
        if let Some((index, entry)) = index.zip(queue.current_entry()) {
            diesel::update(queue_entry::table.find(index))
                .set(queue_entry::cursor.eq(as_i32(entry.cursor())))
                .execute(conn)?;
        }
        Ok(())
    }

    /// Reads the queue, with metadata from the library. If the current track is missing, the next
    /// that isn't becomes current.
    pub fn load(&mut self, library: &mut Database) -> Result<Saved, Error> {
        use schema::{playback, queue_entry};

        let (saved_current, position, recorded, volume): (Option<i32>, Duration, bool, f64) =
            playback::table
                .select((playback::entry, playback::position_ms, playback::recorded, playback::volume))
                .first(&mut self.0)?;
        let rows: Vec<EntryRow> = EntryRow::query()
            .order(queue_entry::entry)
            .load(&mut self.0)?;

        let mut reader = PlayReader::new(library);
        let mut missing = Vec::new();
        let mut entries = Vec::new();
        let mut current = None;
        let mut replaced = false;
        let mut progress = Progress { position: *position, recorded };
        for row in rows {
            let is_current = saved_current == Some(row.entry);
            if is_current {
                current = Some(entries.len());
            }
            let item = self.load_item(&row)?;

            let cursor = as_usize(row.cursor);
            let mut new_cursor = 0;
            let mut tracks = Vec::new();
            for (index, path) in self.load_paths(row.entry)?.into_iter().enumerate() {
                if index == cursor {
                    new_cursor = tracks.len();
                }
                match reader.find(&path)? {
                    Some(track) => tracks.push(track),
                    None => {
                        if is_current && index == cursor {
                            progress = Progress::default();
                        }
                        missing.push(path);
                    },
                }
            }
            let entry = Entry::new(item, tracks).map(|mut entry| {
                let selected = entry.select(new_cursor);
                (entry, selected)
            });
            // If every track from the cursor on is missing, the next entry is current instead.
            let gives_way = !matches!(entry, Some((_, true)));
            entries.extend(entry.map(|(entry, _)| entry));
            if is_current && gives_way {
                current = Some(entries.len());
                replaced = true;
            }
        }

        let mut queue = Queue::restore(entries, current);
        if replaced && let Some(entry) = queue.current_index() {
            queue.select(Slot { entry, track: 0 });
        }
        Ok(Saved { queue, progress, volume: Volume::new(volume), missing })
    }

    fn load_item(&mut self, row: &EntryRow) -> Result<Enqueue, Error> {
        use schema::queue_modifier::dsl::*;

        let names: Vec<ArcStr> = queue_modifier
            .filter(entry.eq(row.entry))
            .order(depth)
            .select(modifier)
            .load(&mut self.0)?;
        names.iter().try_fold(row.item()?, |item, name| {
            Ok(item.modified(Modifier::from_saved_name(name)?))
        })
    }

    fn load_paths(&mut self, index: i32) -> QueryResult<Vec<TrackPath>> {
        use schema::queue_track::dsl::*;

        queue_track
            .filter(entry.eq(index))
            .order(position)
            .select(track_path)
            .load(&mut self.0)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use super::{Progress, Saved, State};
    use crate::{audio::Volume, fixture::Fixture, library::Library, playlist::{List, Playlist, PlaylistFile, PlaylistName, Set}, query::QueryFile, queue::{Enqueue, Entry, Queue, Slot}};

    const PROGRESS: Progress = Progress { position: Duration::from_millis(1234), recorded: true };

    fn volume() -> Volume {
        Volume::new(0.25)
    }

    /// Artist A, with albums X and Y of three tracks each.
    fn library() -> (Fixture, Library) {
        let fixture = Fixture::new();
        for path in ["X/1", "X/2", "X/3", "Y/1", "Y/2", "Y/3"] {
            fixture.track(&format!("A/{path}.flac"), &[("TRACKNUMBER", &path[2..])]);
        }
        let (library, _) = fixture.scan();
        (fixture, library)
    }

    fn queue(library: &mut Library) -> Queue {
        let mut queue = Queue::default();
        for item in [
            Enqueue::Album("A/X".into()),
            Enqueue::Artist("A".into()).shuffled().shuffled(),
            Enqueue::Album("A/Y".into()),
        ] {
            queue.push(Entry::resolve(item, library).unwrap().0.unwrap());
        }
        queue
    }

    fn reload(library: &mut Library) -> Saved {
        State::open(library.data_dir()).unwrap().load(library).unwrap()
    }

    fn describe(queue: &Queue) -> Vec<(Enqueue, Vec<String>)> {
        queue.entries().iter()
            .map(|entry| (
                entry.item().clone(),
                entry.tracks().iter().map(|track| track.path().to_string()).collect(),
            ))
            .collect()
    }

    /// Saves with the slot current, removes the files, then loads again.
    fn without(slot: Slot, files: &[&str]) -> Saved {
        let (fixture, mut library) = library();
        let mut queue = queue(&mut library);
        // Only the albums, because the shuffled entry's order isn't known.
        let shuffled = queue.entries()[1].id();
        queue.remove(shuffled);
        queue.select(slot);
        State::open(library.data_dir()).unwrap().save(&queue, PROGRESS, volume()).unwrap();
        for file in files {
            fs::remove_file(fixture.music.path().join(file)).unwrap();
        }
        library.rescan().unwrap();
        reload(&mut library)
    }

    fn current(saved: &Saved) -> Option<&str> {
        saved.queue.current_track().map(|track| track.path().as_str())
    }

    #[test]
    fn starts_empty() {
        let (_fixture, mut library) = library();
        let saved = reload(&mut library);
        assert!(saved.queue.entries().is_empty());
        assert_eq!(saved.progress, Progress::default());
        assert_eq!(saved.volume, Volume::FULL);
    }

    #[test]
    fn restores_the_queue_progress_and_volume() {
        let (_fixture, mut library) = library();
        let mut queue = queue(&mut library);
        queue.select(Slot { entry: 1, track: 4 });
        State::open(library.data_dir()).unwrap().save(&queue, PROGRESS, volume()).unwrap();
        let saved = reload(&mut library);
        assert_eq!(describe(&saved.queue), describe(&queue));
        assert_eq!(saved.queue.current_slot(), queue.current_slot());
        assert_eq!(saved.progress, PROGRESS);
        assert_eq!(saved.volume, volume());
        assert!(saved.missing.is_empty());
    }

    #[test]
    fn restores_playlists_without_reading_them_again() {
        let (_fixture, mut library) = library();
        let name = |name| PlaylistName::new(name).unwrap();
        let list = Playlist::<List>::new(name("L: 1"), vec!["A/X/3.flac".into(), "A/X/1.flac".into()])
            .write(&mut library)
            .unwrap();
        let set = Playlist::<Set>::new(name("S"), vec!["A/Y/2.flac".into(), "A/X/2.flac".into()])
            .write(&mut library)
            .unwrap();
        let mut queue = Queue::default();
        let items = [
            Enqueue::List { file: list, name: name("L: 1") },
            Enqueue::Set { file: set, name: name("S") }.shuffled(),
        ];
        for item in items {
            queue.push(Entry::resolve(item, &mut library).unwrap().0.unwrap());
        }
        State::open(library.data_dir()).unwrap().save(&queue, PROGRESS, volume()).unwrap();

        fs::remove_dir_all(PlaylistFile::dir(library.data_dir())).unwrap();
        let saved = reload(&mut library);
        assert_eq!(describe(&saved.queue), describe(&queue));
        assert!(saved.missing.is_empty());
    }

    #[test]
    fn restores_queries_without_running_them_again() {
        let (_fixture, mut library) = library();
        let file = QueryFile::from_stem("Y backwards").unwrap();
        fs::create_dir_all(QueryFile::dir(library.data_dir())).unwrap();
        let sql = "SELECT track_path FROM track WHERE album_dir = 'A/Y' ORDER BY track_path DESC";
        fs::write(file.path(library.data_dir()), sql).unwrap();
        let mut queue = Queue::default();
        queue.push(Entry::resolve(Enqueue::Query(file), &mut library).unwrap().0.unwrap());
        State::open(library.data_dir()).unwrap().save(&queue, PROGRESS, volume()).unwrap();

        fs::remove_dir_all(QueryFile::dir(library.data_dir())).unwrap();
        let saved = reload(&mut library);
        assert_eq!(describe(&saved.queue), describe(&queue));
        assert_eq!(describe(&saved.queue)[0].1, ["A/Y/3.flac", "A/Y/2.flac", "A/Y/1.flac"]);
    }

    #[test]
    fn restores_the_end_of_the_queue() {
        let (_fixture, mut library) = library();
        let mut queue = queue(&mut library);
        queue.select(Slot { entry: 2, track: 2 });
        queue.advance();
        State::open(library.data_dir()).unwrap()
            .save(&queue, Progress::default(), Volume::FULL)
            .unwrap();
        let saved = reload(&mut library);
        assert_eq!((saved.queue.entries().len(), saved.queue.current_index()), (3, None));
    }

    #[test]
    fn progress_and_volume_can_be_saved_alone() {
        let (_fixture, mut library) = library();
        let mut queue = queue(&mut library);
        let mut state = State::open(library.data_dir()).unwrap();
        state.save(&queue, Progress::default(), Volume::FULL).unwrap();
        queue.select(Slot { entry: 2, track: 1 });
        state.save_progress(&queue, PROGRESS, volume()).unwrap();
        let saved = reload(&mut library);
        assert_eq!(saved.queue.current_slot(), Some(Slot { entry: 2, track: 1 }));
        assert_eq!(saved.progress, PROGRESS);
        assert_eq!(saved.volume, volume());
    }

    #[test]
    fn missing_tracks_before_the_current_one_do_not_move_it() {
        let saved = without(Slot { entry: 0, track: 2 }, &["A/X/1.flac"]);
        assert_eq!(current(&saved), Some("A/X/3.flac"));
        assert_eq!(saved.progress, PROGRESS);
        assert_eq!(saved.missing, ["A/X/1.flac".into()]);
    }

    #[test]
    fn a_missing_current_track_gives_way_to_the_next() {
        let saved = without(Slot { entry: 0, track: 1 }, &["A/X/2.flac"]);
        assert_eq!(current(&saved), Some("A/X/3.flac"));
        assert_eq!(saved.progress, Progress::default());

        let saved = without(Slot { entry: 0, track: 2 }, &["A/X/3.flac"]);
        assert_eq!(current(&saved), Some("A/Y/1.flac"));
        assert_eq!(saved.progress, Progress::default());

        let files = ["A/X/1.flac", "A/X/2.flac", "A/X/3.flac"];
        let saved = without(Slot { entry: 0, track: 1 }, &files);
        assert_eq!(current(&saved), Some("A/Y/1.flac"));
        assert_eq!(saved.queue.entries().len(), 1);

        let saved = without(Slot { entry: 1, track: 2 }, &["A/Y/3.flac"]);
        assert_eq!(current(&saved), None);
        assert_eq!(saved.progress, Progress::default());
    }
}
