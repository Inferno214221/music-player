use std::fs;

use super::{QueryError, QueryFile, Rows};
use crate::{
    fixture::Fixture,
    history::History,
    library::Library,
    queue::{Enqueue, Entry, Warning},
    storage::Error,
};

/// Artists Alpha (`A/X/1` and `A/X/2`) and Beta (`B/Y/1`), in that library order.
fn library() -> (Fixture, Library) {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X"), ("TRACKNUMBER", "1")])
        .track("A/X/2.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X"), ("TRACKNUMBER", "2")])
        .track("B/Y/1.flac", &[("ALBUMARTIST", "Beta"), ("ALBUM", "Y")]);
    let (library, _) = fixture.scan();
    (fixture, library)
}

fn run(library: &mut Library, sql: &str) -> Rows {
    library.run_query(sql).unwrap()
}

fn tracks(paths: &[&str]) -> Rows {
    Rows::Tracks(paths.iter().copied().map(Into::into).collect())
}

#[test]
fn rows_are_typed_by_their_smallest_identifier() {
    let (_fixture, mut library) = library();
    let all = run(&mut library, "SELECT * FROM track ORDER BY track_path");
    assert_eq!(all, tracks(&["A/X/1.flac", "A/X/2.flac", "B/Y/1.flac"]));
    let albums = run(&mut library, "SELECT artist_dir, album_dir FROM album ORDER BY album_dir DESC");
    assert_eq!(albums, Rows::Albums(vec!["B/Y".into(), "A/X".into()]));
    let artists = run(&mut library, "SELECT name, artist_dir FROM artist ORDER BY name");
    assert_eq!(artists, Rows::Artists(vec!["A".into(), "B".into()]));
}

#[test]
fn order_and_repeats_are_kept_and_no_rows_have_no_type() {
    let (_fixture, mut library) = library();
    let repeated = "SELECT 'B/Y/1.flac' AS track_path UNION ALL SELECT 'A/X/1.flac' UNION ALL SELECT 'B/Y/1.flac'";
    assert_eq!(run(&mut library, repeated), tracks(&["B/Y/1.flac", "A/X/1.flac", "B/Y/1.flac"]));
    assert_eq!(run(&mut library, "SELECT * FROM track WHERE 0"), Rows::Empty);
}

#[test]
fn missing_and_null_identifiers_are_errors() {
    let (_fixture, mut library) = library();
    let missing = library.run_query("SELECT title FROM track");
    assert!(matches!(missing, Err(Error::Query(QueryError::NoIdentifier))));
    let null = library.run_query("SELECT 'A/X/1.flac' AS track_path UNION ALL SELECT NULL");
    assert!(matches!(null, Err(Error::Query(QueryError::NullIdentifier { column: "track_path", row: 2 }))));
    let invalid = library.run_query("SELECT FROM");
    assert!(matches!(invalid, Err(Error::Query(QueryError::Sql(_)))));
}

#[test]
fn queries_can_only_read() {
    let (fixture, mut library) = library();
    let other = fixture.data.path().join("other.sqlite");
    for sql in [
        "DELETE FROM track",
        "INSERT INTO track_artist VALUES ('A/X/1.flac', 'Someone')",
        "UPDATE track SET title = 'changed'",
        "DROP TABLE track",
        "CREATE TEMP TABLE scratch (value)",
        "PRAGMA user_version = 1",
        &format!("ATTACH DATABASE '{}' AS other", other.display()),
        "DELETE FROM history.history",
    ] {
        let result = library.run_query(sql);
        assert!(matches!(result, Err(Error::Query(QueryError::Sql(_)))), "{sql} wasn't refused");
    }
    assert!(!other.exists());
    assert_eq!(library.all_tracks().unwrap().len(), 3);
}

#[test]
fn recursive_queries_can_read() {
    let (_fixture, mut library) = library();
    let sql = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2) \
        SELECT 'A/X/' || i || '.flac' AS track_path FROM n";
    assert_eq!(run(&mut library, sql), tracks(&["A/X/1.flac", "A/X/2.flac"]));
}

#[test]
fn only_the_first_statement_runs() {
    let (_fixture, mut library) = library();
    let rows = run(&mut library, "SELECT artist_dir FROM artist ORDER BY 1; SELECT nonsense FROM nowhere");
    assert_eq!(rows, Rows::Artists(vec!["A".into(), "B".into()]));
}

#[test]
fn the_history_can_be_read_and_rows_not_in_the_library_are_left_out() {
    let (_fixture, mut library) = library();
    let mut history = History::open(library.data_dir()).unwrap();
    for path in ["B/Y/1.flac", "Z/gone.flac", "A/X/2.flac"] {
        history.record(&path.into()).unwrap();
    }
    let played = run(&mut library, "SELECT track_path FROM history.history ORDER BY rowid");
    assert_eq!(played, tracks(&["B/Y/1.flac", "Z/gone.flac", "A/X/2.flac"]));

    let resolved = played.resolve(&mut library).unwrap();
    let paths: Vec<&str> = resolved.tracks.iter().map(|track| track.path().as_str()).collect();
    assert_eq!(paths, ["B/Y/1.flac", "A/X/2.flac"]);
    assert_eq!(resolved.warnings, [Warning::Missing("Z/gone.flac".into())]);

    let albums = Rows::Albums(vec!["Z/Gone".into(), "B/Y".into()]).resolve(&mut library).unwrap();
    assert_eq!(albums.tracks.len(), 1);
    assert_eq!(albums.warnings, [Warning::MissingAlbum("Z/Gone".into())]);
    let artists = Rows::Artists(vec!["A".into(), "Z".into()]).resolve(&mut library).unwrap();
    assert_eq!(artists.tracks.len(), 2);
    assert_eq!(artists.warnings, [Warning::MissingArtist("Z".into())]);
}

#[test]
fn a_query_is_queued_as_the_tracks_of_its_rows() {
    let (_fixture, mut library) = library();
    let file = QueryFile::from_stem("Alpha then Beta").unwrap();
    fs::create_dir_all(QueryFile::dir(library.data_dir())).unwrap();
    fs::write(file.path(library.data_dir()), "SELECT artist_dir FROM artist ORDER BY name DESC").unwrap();

    let (entry, warnings) = Entry::resolve(Enqueue::Query(file), &mut library).unwrap();
    let entry = entry.unwrap();
    let paths: Vec<&str> = entry.tracks().iter().map(|track| track.path().as_str()).collect();
    assert_eq!(paths, ["B/Y/1.flac", "A/X/1.flac", "A/X/2.flac"]);
    assert!(warnings.is_empty());

    let missing = Entry::resolve(Enqueue::Query(QueryFile::from_stem("missing").unwrap()), &mut library);
    assert!(matches!(missing, Err(Error::Io(_))));
}

#[test]
fn every_query_is_listed_by_name() {
    let (_fixture, library) = library();
    assert_eq!(QueryFile::all(library.data_dir()).unwrap(), []);
    let dir = QueryFile::dir(library.data_dir());
    fs::create_dir_all(&dir).unwrap();
    for name in ["b.sql", "A.sql", "c.txt", ".hidden.sql", "C.sql"] {
        fs::write(dir.join(name), "SELECT 1").unwrap();
    }
    let names: Vec<String> = QueryFile::all(library.data_dir()).unwrap().iter().map(ToString::to_string).collect();
    assert_eq!(names, ["A", "b", "C"]);
}

#[test]
fn file_names_are_checked() {
    assert!(QueryFile::from_stem("Recent plays").is_some());
    for stem in ["", "a.b", "a/b", "a:b"] {
        assert!(QueryFile::from_stem(stem).is_none(), "{stem}");
    }
}
