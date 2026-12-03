mod schema;

use std::{path::{Path, PathBuf}, sync::Arc};

use diesel::{dsl::sql, prelude::*, sql_types::Text};
use diesel_migrations::{EmbeddedMigrations, embed_migrations};

use crate::{library::Database, model::{ArcStr, TrackPath}, queue::{Play, PlayReader}, storage::{self, Error}};

/// `history.sqlite`, a permanent record of what played.
pub struct History(SqliteConnection);

/// Identifies a play in the history. Later plays have greater identifiers.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayId(i64);

impl PlayId {
    pub fn number(self) -> i64 {
        self.0
    }
}

/// A track in the history, when it was played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    pub id: PlayId,
    pub track: Arc<Play>,
    /// In local time, as `YYYY-MM-DD HH:MM:SS`.
    pub played_at: ArcStr,
}

/// Part of the history, newest first.
#[derive(Debug, Default)]
pub struct HistoryPage {
    pub played: Vec<Played>,
    /// How many were left out, because their tracks aren't in the library.
    pub hidden: usize,
    /// The newest and oldest plays read, including hidden ones, to continue from.
    pub newest: Option<PlayId>,
    pub oldest: Option<PlayId>,
}

impl History {
    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/history");

    pub fn open(data_dir: &Path) -> Result<Self, Error> {
        storage::connect_migrated(&Self::path(data_dir), Self::MIGRATIONS).map(History)
    }

    /// Where a library's history is, within its data directory.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("history.sqlite")
    }

    /// Adds a track to the end, as played now.
    pub fn record(&mut self, track: &TrackPath) -> QueryResult<()> {
        use schema::history::dsl::*;

        diesel::insert_into(history)
            .values((track_path.eq(track), played_at.eq(sql::<Text>("datetime('now')"))))
            .execute(&mut self.0)?;
        Ok(())
    }

    /// Up to `limit` plays before another, or the latest if there isn't one. Hidden plays count
    /// towards the limit, so fewer than `limit` plays are returned only if there are no more.
    pub fn before(
        &mut self,
        before: Option<PlayId>,
        limit: i64,
        library: &mut Database,
    ) -> QueryResult<HistoryPage> {
        use schema::history::dsl::*;

        let mut query = history.into_boxed();
        if let Some(PlayId(before)) = before {
            query = query.filter(history_id.lt(before));
        }
        let rows = query
            .select((history_id, track_path, sql::<Text>("datetime(played_at, 'localtime')")))
            .order(history_id.desc())
            .limit(limit)
            .load(&mut self.0)?;
        Self::page(rows, library)
    }

    /// Every play after another.
    pub fn after(&mut self, after: PlayId, library: &mut Database) -> QueryResult<HistoryPage> {
        use schema::history::dsl::*;

        let rows = history
            .filter(history_id.gt(after.0))
            .select((history_id, track_path, sql::<Text>("datetime(played_at, 'localtime')")))
            .order(history_id.desc())
            .load(&mut self.0)?;
        Self::page(rows, library)
    }

    /// Reads the tracks of plays, newest first, hiding those that aren't in the library.
    fn page(rows: Vec<(i64, TrackPath, ArcStr)>, library: &mut Database) -> QueryResult<HistoryPage> {
        let mut page = HistoryPage {
            newest: rows.first().map(|row| PlayId(row.0)),
            oldest: rows.last().map(|row| PlayId(row.0)),
            ..HistoryPage::default()
        };
        let mut reader = PlayReader::new(library);
        for (id, path, played_at) in rows {
            match reader.find(&path)? {
                Some(track) => page.played.push(Played { id: PlayId(id), track, played_at }),
                None => page.hidden += 1,
            }
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::History;
    use crate::fixture::Fixture;

    #[test]
    fn keeps_plays_in_order() {
        let fixture = Fixture::new();
        fixture.track("A/X/1.flac", &[]).track("A/X/2.flac", &[]);
        let (mut library, _) = fixture.scan();
        let mut history = History::open(library.data_dir()).unwrap();
        for path in ["A/X/1.flac", "A/X/2.flac", "A/X/1.flac"] {
            history.record(&path.into()).unwrap();
        }
        drop(history);

        let mut history = History::open(library.data_dir()).unwrap();
        let page = history.before(None, 2, &mut library).unwrap();
        let paths: Vec<_> = page.played.iter().map(|played| played.track.path().as_str()).collect();
        assert_eq!(paths, ["A/X/1.flac", "A/X/2.flac"]);
        assert_eq!(page.played[0].played_at.len(), "YYYY-MM-DD HH:MM:SS".len());
    }

    #[test]
    fn pages_continue_before_and_after() {
        let fixture = Fixture::new();
        fixture.track("A/X/1.flac", &[]).track("A/X/2.flac", &[]).track("A/X/3.flac", &[]);
        let (mut library, _) = fixture.scan();
        let mut history = History::open(library.data_dir()).unwrap();
        let paths = |page: &super::HistoryPage| -> Vec<String> {
            page.played.iter().map(|played| played.track.path().to_string()).collect()
        };
        for path in ["A/X/1.flac", "A/X/2.flac", "A/X/3.flac"] {
            history.record(&path.into()).unwrap();
        }

        let newest = history.before(None, 2, &mut library).unwrap();
        assert_eq!(paths(&newest), ["A/X/3.flac", "A/X/2.flac"]);
        let older = history.before(newest.oldest, 2, &mut library).unwrap();
        assert_eq!(paths(&older), ["A/X/1.flac"]);
        assert!(history.before(older.oldest, 2, &mut library).unwrap().played.is_empty());

        history.record(&"A/X/1.flac".into()).unwrap();
        let later = history.after(newest.newest.unwrap(), &mut library).unwrap();
        assert_eq!(paths(&later), ["A/X/1.flac"]);
        assert!(history.after(later.newest.unwrap(), &mut library).unwrap().played.is_empty());
    }

    #[test]
    fn hides_missing_tracks_until_they_return() {
        let fixture = Fixture::new();
        fixture.track("A/X/1.flac", &[]).track("A/X/2.flac", &[]);
        let (mut library, _) = fixture.scan();
        let mut history = History::open(library.data_dir()).unwrap();
        history.record(&"A/X/1.flac".into()).unwrap();

        fs::remove_file(library.root().join("A/X/1.flac")).unwrap();
        library.rescan().unwrap();
        let page = history.before(None, 10, &mut library).unwrap();
        assert_eq!((page.played.len(), page.hidden), (0, 1));
        // A hidden play is still read, so later pages continue past it.
        assert!(page.oldest.is_some());

        fixture.track("A/X/1.flac", &[]);
        library.rescan().unwrap();
        let page = history.before(None, 10, &mut library).unwrap();
        assert_eq!((page.played.len(), page.hidden), (1, 0));
    }
}
