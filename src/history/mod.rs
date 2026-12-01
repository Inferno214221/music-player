mod schema;

use std::path::Path;

use diesel::{dsl::sql, prelude::*, sql_types::Text};
use diesel_migrations::{EmbeddedMigrations, embed_migrations};

use crate::{library::Database, model::{ArcStr, Track, TrackPath}, storage::{self, Error}};

/// `history.sqlite`, a permanent record of what played.
pub struct History(SqliteConnection);

/// A track in the history, when it was played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    pub track: Track,
    /// In UTC, as `YYYY-MM-DD HH:MM:SS`.
    pub played_at: ArcStr,
}

/// Part of the history, newest first.
#[derive(Debug, Default)]
pub struct HistoryPage {
    pub played: Vec<Played>,
    /// How many were left out, because their tracks aren't in the library.
    pub hidden: usize,
}

impl History {
    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/history");

    pub fn open(data_dir: &Path) -> Result<Self, Error> {
        let path = data_dir.join("history.sqlite");
        storage::connect_migrated(&path, Self::MIGRATIONS).map(History)
    }

    /// Adds a track to the end, as played now.
    pub fn record(&mut self, track: &TrackPath) -> QueryResult<()> {
        use schema::history::dsl::*;

        diesel::insert_into(history)
            .values((track_path.eq(track), played_at.eq(sql::<Text>("datetime('now')"))))
            .execute(&mut self.0)?;
        Ok(())
    }

    /// The last `limit` tracks played, including those that are hidden.
    pub fn recent(&mut self, limit: i64, library: &mut Database) -> QueryResult<HistoryPage> {
        use schema::history::dsl::*;

        let rows: Vec<(TrackPath, ArcStr)> = history
            .select((track_path, played_at))
            .order(history_id.desc())
            .limit(limit)
            .load(&mut self.0)?;

        let mut page = HistoryPage::default();
        for (path, at) in rows {
            match library.track(&path)? {
                Some(track) => page.played.push(Played { track, played_at: at }),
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
        let page = history.recent(2, &mut library).unwrap();
        let paths: Vec<_> = page.played.iter().map(|played| played.track.path().as_str()).collect();
        assert_eq!(paths, ["A/X/1.flac", "A/X/2.flac"]);
        assert_eq!(page.played[0].played_at.len(), "YYYY-MM-DD HH:MM:SS".len());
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
        let page = history.recent(10, &mut library).unwrap();
        assert_eq!((page.played.len(), page.hidden), (0, 1));

        fixture.track("A/X/1.flac", &[]);
        library.rescan().unwrap();
        let page = history.recent(10, &mut library).unwrap();
        assert_eq!((page.played.len(), page.hidden), (1, 0));
    }
}
