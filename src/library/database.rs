use std::{collections::HashSet, fs, io, path::{self as std_path, Path, PathBuf}, sync::Arc};

use diesel::{connection::SimpleConnection, dsl::sql, prelude::*, sql_types::{Bool, Integer, Nullable, Text}};

use super::{scanner::Scan, schema, sort::{AlbumKey, ArtistKey, Sorting}};
use crate::{model::{Album, AlbumDir, AlbumType, Artist, ArtistDir, Track, TrackArtist, TrackPath, TrackPerformer, Tracklist, TracklistPath, TracklistTrack}, storage::{self, Error}, util};

#[diesel::declare_sql_function]
extern "SQL" {
    fn coalesce(first: Nullable<Text>, second: Nullable<Text>) -> Nullable<Text>;
}

/// `library.sqlite`, which can be rebuilt from the library's files.
pub struct Database(SqliteConnection);

impl Database {
    const SCHEMA: &str = include_str!("schema.sql");

    /// Changes whenever the schema does, so that a database with another schema is recreated.
    const VERSION: i32 = Self::hash(Self::SCHEMA);

    /// FNV-1a, always odd because 0 is the version of an empty database.
    const fn hash(text: &str) -> i32 {
        let bytes = text.as_bytes();
        let mut hash: u32 = 0x811c_9dc5;
        let mut index = 0;
        while index < bytes.len() {
            hash = (hash ^ bytes[index] as u32).wrapping_mul(0x0100_0193);
            index += 1;
        }
        (hash | 1).cast_signed()
    }

    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut conn = storage::connect(path)?;
        if Self::version(&mut conn)? != Self::VERSION {
            drop(conn);
            Self::remove(path)?;
            conn = storage::connect(path)?;
            Self::create(&mut conn)?;
        }
        Ok(Database(conn))
    }

    fn version(conn: &mut SqliteConnection) -> QueryResult<i32> {
        sql::<Integer>("PRAGMA user_version").get_result(conn)
    }

    fn create(conn: &mut SqliteConnection) -> QueryResult<()> {
        conn.transaction(|conn| {
            conn.batch_execute(Self::SCHEMA)?;
            conn.batch_execute(&format!("PRAGMA user_version = {}", Self::VERSION))
        })
    }

    /// Removes the database, with the other files used by its write-ahead log.
    fn remove(path: &Path) -> io::Result<()> {
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            match fs::remove_file(PathBuf::from(file)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => (),
            }
        }
        Ok(())
    }

    /// Replaces every row in one transaction, leaving no playlists' rows, which aren't scanned.
    pub(super) fn replace(&mut self, scan: &Scan) -> QueryResult<()> {
        self.0.transaction(|conn| {
            Self::clear(conn)?;
            for artist in &scan.artists {
                artist.insert_into(schema::artist::table).execute(conn)?;
            }
            for scanned in &scan.albums {
                let album = &scanned.album;
                album.insert_into(schema::album::table).execute(conn)?;
                for release_type in &scanned.release_types {
                    AlbumType { album_dir: &album.album_dir, release_type }
                        .insert_into(schema::album_type::table)
                        .execute(conn)?;
                }
            }
            for scanned in &scan.tracks {
                let track_path = &scanned.track.track_path;
                (&scanned.track).insert_into(schema::track::table).execute(conn)?;
                for name in &scanned.artists {
                    TrackArtist { track_path, name }
                        .insert_into(schema::track_artist::table)
                        .execute(conn)?;
                }
                for name in &scanned.performers {
                    TrackPerformer { track_path, name }
                        .insert_into(schema::track_performer::table)
                        .execute(conn)?;
                }
            }
            for scanned in &scan.tracklists {
                let tracklist_path = &scanned.tracklist.tracklist_path;
                (&scanned.tracklist).insert_into(schema::tracklist::table).execute(conn)?;
                for (position, track_path) in (1..).zip(&scanned.tracks) {
                    TracklistTrack { tracklist_path, position, track_path }
                        .insert_into(schema::tracklist_track::table)
                        .execute(conn)?;
                }
            }
            Ok(())
        })
    }

    /// Replaces the rows of the List or Set called `name` with its `entries`, in their order, leaving
    /// out those that aren't tracks in the library.
    pub(crate) fn set_playlist_tracks(&mut self, name: &str, entries: &[TrackPath]) -> QueryResult<()> {
        use schema::{playlist_track, track};

        self.0.transaction(|conn| {
            let found: HashSet<TrackPath> = track::table
                .filter(track::track_path.eq_any(entries))
                .select(track::track_path)
                .load(conn)?
                .into_iter()
                .collect();
            Self::delete_playlist_tracks(conn, name)?;
            for (position, path) in (1..).zip(entries.iter().filter(|path| found.contains(path))) {
                diesel::insert_into(playlist_track::table)
                    .values((
                        playlist_track::playlist.eq(name),
                        playlist_track::position.eq(position),
                        playlist_track::track_path.eq(path),
                    ))
                    .execute(conn)?;
            }
            Ok(())
        })
    }

    /// Removes the rows of the List or Set called `name`.
    pub(crate) fn remove_playlist_tracks(&mut self, name: &str) -> QueryResult<()> {
        Self::delete_playlist_tracks(&mut self.0, name)
    }

    fn delete_playlist_tracks(conn: &mut SqliteConnection, name: &str) -> QueryResult<()> {
        use schema::playlist_track::dsl::*;

        diesel::delete(playlist_track.filter(playlist.eq(name))).execute(conn)?;
        Ok(())
    }

    /// Deletes every row, with those that refer to others first.
    fn clear(conn: &mut SqliteConnection) -> QueryResult<()> {
        diesel::delete(schema::playlist_track::table).execute(conn)?;
        diesel::delete(schema::tracklist_track::table).execute(conn)?;
        diesel::delete(schema::tracklist::table).execute(conn)?;
        diesel::delete(schema::track_performer::table).execute(conn)?;
        diesel::delete(schema::track_artist::table).execute(conn)?;
        diesel::delete(schema::album_type::table).execute(conn)?;
        diesel::delete(schema::track::table).execute(conn)?;
        diesel::delete(schema::album::table).execute(conn)?;
        diesel::delete(schema::artist::table).execute(conn)?;
        Ok(())
    }

    /// Every artist, in library order.
    pub fn artists(&mut self) -> QueryResult<Vec<Artist>> {
        use schema::artist::dsl::*;

        Artist::query().order((sort_name, artist_dir)).load(&mut self.0)
    }

    pub fn artist(&mut self, dir: &ArtistDir) -> QueryResult<Artist> {
        use schema::artist::dsl::*;

        Artist::query().filter(artist_dir.eq(dir)).first(&mut self.0)
    }

    pub fn album(&mut self, dir: &AlbumDir) -> QueryResult<Album> {
        use schema::album::dsl::*;

        Album::query().filter(album_dir.eq(dir)).first(&mut self.0)
    }

    /// An artist's albums, in library order.
    pub fn albums(&mut self, artist: &ArtistDir) -> QueryResult<Vec<Album>> {
        use schema::album::dsl::*;

        Album::query()
            .filter(artist_dir.eq(artist))
            .order((coalesce(original_date, date), title, album_dir))
            .load(&mut self.0)
    }

    /// Every album with its artist, in library order.
    pub fn all_albums(&mut self) -> QueryResult<Vec<(Album, Artist)>> {
        use schema::{album, artist};

        album::table
            .inner_join(artist::table)
            .select((Album::as_select(), Artist::as_select()))
            .order((
                (artist::sort_name, artist::artist_dir),
                (coalesce(album::original_date, album::date), album::title, album::album_dir),
            ))
            .load(&mut self.0)
    }

    /// Makes a history readable in queries, as `history.history`, without allowing changes to it.
    pub(super) fn attach_history(&mut self, path: &Path) -> Result<(), Error> {
        // Unlike canonicalising, this doesn't follow symlinks.
        let uri = format!("{}?mode=ro", util::file_url(&std_path::absolute(path)?));
        diesel::sql_query("ATTACH DATABASE ? AS history")
            .bind::<Text, _>(uri)
            .execute(&mut self.0)?;
        Ok(())
    }

    /// Every artist, sorted as chosen.
    pub fn sorted_artists(&mut self, sorting: Sorting<ArtistKey>) -> QueryResult<Vec<Artist>> {
        use schema::artist;

        Artist::query()
            .order(sql::<Bool>(&sorting.order_by()))
            .then_order_by((artist::sort_name, artist::artist_dir))
            .load(&mut self.0)
    }

    /// Every album with its artist, sorted as chosen.
    pub fn sorted_albums(&mut self, sorting: Sorting<AlbumKey>) -> QueryResult<Vec<(Album, Artist)>> {
        use schema::{album, artist};

        album::table
            .inner_join(artist::table)
            .select((Album::as_select(), Artist::as_select()))
            .order(sql::<Bool>(&sorting.order_by()))
            .then_order_by((
                (artist::sort_name, artist::artist_dir),
                (coalesce(album::original_date, album::date), album::title, album::album_dir),
            ))
            .load(&mut self.0)
    }

    /// An artist's albums, sorted as chosen.
    pub fn sorted_albums_of(
        &mut self,
        artist_dir: &ArtistDir,
        sorting: Sorting<AlbumKey>,
    ) -> QueryResult<Vec<Album>> {
        use schema::{album, artist};

        // The artist is joined, as sorting by its name refers to it.
        album::table
            .inner_join(artist::table)
            .filter(album::artist_dir.eq(artist_dir))
            .select(Album::as_select())
            .order(sql::<Bool>(&sorting.order_by()))
            .then_order_by((coalesce(album::original_date, album::date), album::title, album::album_dir))
            .load(&mut self.0)
    }

    /// An album's tracks, in library order, including any that aren't in a tracklist.
    pub fn tracks(&mut self, album: &AlbumDir) -> QueryResult<Vec<Track>> {
        use schema::track::dsl::*;

        Track::query()
            .filter(album_dir.eq(album))
            .order((disc_number, track_number, track_path))
            .load(&mut self.0)
    }

    /// Every track, in library order.
    pub fn all_tracks(&mut self) -> QueryResult<Vec<Track>> {
        use schema::{album, artist, track};

        Track::query()
            .inner_join(album::table)
            .inner_join(artist::table)
            .order((
                (artist::sort_name, artist::artist_dir),
                (coalesce(album::original_date, album::date), album::title, album::album_dir),
                (track::disc_number, track::track_number, track::track_path),
            ))
            .load(&mut self.0)
    }

    /// The tracks at these paths, in library order and without repeats. Paths that aren't tracks in
    /// the library are left out.
    pub fn tracks_at(&mut self, paths: &[TrackPath]) -> QueryResult<Vec<Track>> {
        use schema::{album, artist, track};

        Track::query()
            .inner_join(album::table)
            .inner_join(artist::table)
            .filter(track::track_path.eq_any(paths))
            .order((
                (artist::sort_name, artist::artist_dir),
                (coalesce(album::original_date, album::date), album::title, album::album_dir),
                (track::disc_number, track::track_number, track::track_path),
            ))
            .load(&mut self.0)
    }

    pub fn release_types(&mut self, album: &AlbumDir) -> QueryResult<Vec<Arc<str>>> {
        use schema::album_type::dsl::*;

        album_type
            .filter(album_dir.eq(album))
            .order(release_type)
            .select(release_type)
            .load(&mut self.0)
    }

    /// An album's tracklists, with the default first.
    pub fn tracklists(&mut self, album: &AlbumDir) -> QueryResult<Vec<Tracklist>> {
        use schema::tracklist::dsl::*;

        Tracklist::query()
            .filter(album_dir.eq(album))
            .order((is_default.desc(), name, tracklist_path))
            .load(&mut self.0)
    }

    pub fn default_tracklist(&mut self, album: &AlbumDir) -> QueryResult<Option<Tracklist>> {
        use schema::tracklist::dsl::*;

        Tracklist::query()
            .filter(album_dir.eq(album).and(is_default))
            .first(&mut self.0)
            .optional()
    }

    /// The tracks of an album's default tracklist, which is what queueing the album yields, or every
    /// track if it doesn't have one.
    pub fn default_tracks(&mut self, album: &AlbumDir) -> QueryResult<Vec<Track>> {
        match self.default_tracklist(album)? {
            Some(tracklist) => self.tracklist_tracks(tracklist.path()),
            None => self.tracks(album),
        }
    }

    /// The tracks of a tracklist, in its own order.
    pub fn tracklist_tracks(&mut self, tracklist: &TracklistPath) -> QueryResult<Vec<Track>> {
        use schema::tracklist_track;

        Track::query()
            .inner_join(tracklist_track::table)
            .filter(tracklist_track::tracklist_path.eq(tracklist))
            .order(tracklist_track::position)
            .load(&mut self.0)
    }

    pub fn track(&mut self, path: &TrackPath) -> QueryResult<Option<Track>> {
        use schema::track::dsl::*;

        Track::query().filter(track_path.eq(path)).first(&mut self.0).optional()
    }
}
