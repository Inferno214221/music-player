use std::fs;

use super::{QueryError, QueryFile, Rows};
use crate::{
    artwork::CoverGrid,
    fixture::Fixture,
    history::History,
    library::Library,
    playlist::{List, NameOwner, Playlist, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName},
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

fn name(name: &str) -> PlaylistName {
    PlaylistName::new(name).unwrap()
}

fn files_in(library: &Library) -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(QueryFile::dir(library.data_dir())).unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    files
}

fn is_taken(result: Result<QueryFile, PlaylistError>, by: NameOwner) -> bool {
    matches!(result, Err(PlaylistError::Taken(owner)) if owner == by)
}

#[test]
fn new_queries_list_every_track_in_library_order() {
    let (_fixture, mut library) = library();
    let file = QueryFile::create(&name("Every: track"), library.data_dir()).unwrap();
    assert_eq!(file.as_str(), "Every_ track");
    let every: Vec<String> = library.all_tracks().unwrap().iter().map(|track| track.path().to_string()).collect();
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    assert_eq!(file.run(&mut library).unwrap(), tracks(&every));
}

#[test]
fn names_are_shared_with_playlists_ignoring_case() {
    let (_fixture, mut library) = library();
    Playlist::<List>::new(name("Mix"), Vec::new()).write(&mut library).unwrap();
    assert!(is_taken(QueryFile::create(&name("MIX"), library.data_dir()), NameOwner::List));
    QueryFile::create(&name("Recent"), library.data_dir()).unwrap();
    assert!(is_taken(QueryFile::create(&name("recent"), library.data_dir()), NameOwner::Query));
    let playlist = PlaylistKind::Set.create(name("RECENT"), &mut library);
    assert!(matches!(playlist, Err(PlaylistError::Taken(NameOwner::Query))));
}

#[test]
fn renaming_moves_the_file_and_image_and_deleting_removes_them() {
    let (fixture, mut library) = library();
    let data_dir = library.data_dir();
    let file = QueryFile::create(&name("Old"), data_dir).unwrap();
    let source = fixture.data.path().join("picked.PNG");
    fs::write(&source, "image").unwrap();
    file.set_image(data_dir, &source).unwrap();
    QueryFile::create(&name("Other"), data_dir).unwrap();

    assert!(is_taken(file.rename(&name("other"), data_dir), NameOwner::Query));
    let renamed = file.rename(&name("New"), data_dir).unwrap();
    assert_eq!(files_in(&library), ["New.png", "New.sql", "Other.sql"]);
    assert_eq!(fs::read_to_string(renamed.path(data_dir)).unwrap(), QueryFile::EXAMPLE);
    // A change of case alone.
    let renamed = renamed.rename(&name("NEW"), data_dir).unwrap();
    assert_eq!(files_in(&library), ["NEW.png", "NEW.sql", "Other.sql"]);

    renamed.remove_image(&mut library).unwrap();
    let data_dir = library.data_dir();
    assert_eq!(renamed.image(data_dir), None);
    renamed.set_image(data_dir, &source).unwrap();
    renamed.delete(data_dir).unwrap();
    assert_eq!(files_in(&library), ["Other.sql"]);
}

#[test]
fn runs_ask_for_an_image_of_the_first_rows_with_one() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X")])
        .write("A/X/cover.png", Fixture::png())
        .write("A/mug.png", Fixture::png())
        .track("B/Y/1.flac", &[("ALBUMARTIST", "Beta"), ("ALBUM", "Y")])
        .track("C/Z/1.flac", &[("ALBUMARTIST", "Gamma"), ("ALBUM", "Z")])
        .write("C/Z/cover.png", Fixture::png())
        .write("C/mug.png", Fixture::png());
    let (mut library, _) = fixture.scan();
    let file = QueryFile::create(&name("Q"), library.data_dir()).unwrap();
    let image_of = |sql: &str, library: &mut Library| {
        file.write(library.data_dir(), sql).unwrap();
        file.run(library).unwrap();
        let requests = library.take_image_requests();
        let images = requests.images();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, "Q.sql");
        images[0].1.iter().map(|image| image.to_string()).collect::<Vec<_>>()
    };

    // Tracks and albums by their albums' covers, and artists by their mugs, skipping those without.
    let tracks = "SELECT track_path FROM track ORDER BY track_path DESC";
    assert_eq!(image_of(tracks, &mut library), ["C/Z/cover.png", "A/X/cover.png"]);
    let albums = "SELECT album_dir FROM album ORDER BY album_dir";
    assert_eq!(image_of(albums, &mut library), ["A/X/cover.png", "C/Z/cover.png"]);
    let artists = "SELECT artist_dir FROM artist ORDER BY artist_dir DESC";
    assert_eq!(image_of(artists, &mut library), ["C/mug.png", "A/mug.png"]);
    // A query without rows has none.
    assert_eq!(image_of("SELECT * FROM track WHERE 0", &mut library), Vec::<String>::new());

    // Nor does one that fails, which leaves the image as it was.
    file.write(library.data_dir(), "SELECT nonsense").unwrap();
    assert!(file.run(&mut library).is_err());
    assert!(library.take_image_requests().is_empty());

    // Removing a chosen image runs it again.
    file.write(library.data_dir(), artists).unwrap();
    let source = fixture.data.path().join("picked.png");
    fs::write(&source, Fixture::png()).unwrap();
    file.set_image(library.data_dir(), &source).unwrap();
    file.remove_image(&mut library).unwrap();
    let requests = library.take_image_requests();
    assert_eq!(requests.images(), [("Q.sql".to_owned(), vec!["C/mug.png", "A/mug.png"])]);
    assert!(requests.make(library.root()));
    assert_eq!(files_in(&library), ["Q.generated.jpg", "Q.sql"]);

    // So does a scan, which goes on even if one fails.
    let broken = QueryFile::create(&name("Broken"), library.data_dir()).unwrap();
    broken.write(library.data_dir(), "SELECT nonsense").unwrap();
    fs::remove_file(library.root().join("C/mug.png")).unwrap();
    library.rescan().unwrap();
    let requests = library.take_image_requests();
    assert_eq!(requests.images(), [("Q.sql".to_owned(), vec!["A/mug.png"])]);
}

#[test]
fn generated_images_move_with_their_queries_and_go_when_one_is_chosen() {
    let (fixture, mut library) = library();
    let (data_dir, root) = (library.data_dir(), library.root());
    let file = QueryFile::create(&name("Old"), data_dir).unwrap();
    image::RgbImage::new(100, 100).save(root.join("A/mug.png")).unwrap();
    let grid = CoverGrid::new(["A/mug.png"]);

    assert!(file.generate_image(data_dir, &grid, root).unwrap());
    let renamed = file.rename(&name("New"), data_dir).unwrap();
    assert_eq!(files_in(&library), ["New.generated.jpg", "New.sql"]);
    assert_eq!(renamed.generated_image(data_dir), Some(QueryFile::dir(data_dir).join("New.generated.jpg")));

    let source = fixture.data.path().join("picked.webp");
    fs::write(&source, "image").unwrap();
    renamed.set_image(data_dir, &source).unwrap();
    assert_eq!(files_in(&library), ["New.sql", "New.webp"]);
    renamed.remove_image(&mut library).unwrap();
    let (data_dir, root) = (library.data_dir(), library.root());
    renamed.generate_image(data_dir, &grid, root).unwrap();
    renamed.delete(data_dir).unwrap();
    assert_eq!(files_in(&library), Vec::<String>::new());
}

/// The kind, name and entries of a playlist, as read from its file.
fn read(file: &PlaylistFile, library: &mut Library) -> (PlaylistKind, String, Vec<String>) {
    let (playlist, _) = file.read(library).unwrap();
    let entries = playlist.entries().iter().map(ToString::to_string).collect();
    (playlist.kind(), playlist.name().to_string(), entries)
}

#[test]
fn converting_replaces_a_query_with_the_tracks_it_would_queue() {
    let (_fixture, mut library) = library();
    let convert = |stem: &str, sql: &str, kind: PlaylistKind, library: &mut Library| {
        let file = QueryFile::create(&name(stem), library.data_dir()).unwrap();
        file.write(library.data_dir(), sql).unwrap();
        let playlist = file.convert(kind, library).unwrap();
        assert_eq!(files_in(library), Vec::<String>::new());
        read(&playlist, library)
    };

    // A row that isn't in the library is left out.
    let repeated = "SELECT 'B/Y/1.flac' AS track_path UNION ALL SELECT 'Z/gone.flac' \
        UNION ALL SELECT 'A/X/1.flac' UNION ALL SELECT 'B/Y/1.flac'";
    assert_eq!(
        convert("List", repeated, PlaylistKind::List, &mut library),
        (PlaylistKind::List, "List".to_owned(), ["B/Y/1.flac", "A/X/1.flac", "B/Y/1.flac"].map(String::from).into()),
    );
    assert_eq!(
        convert("Set", repeated, PlaylistKind::Set, &mut library),
        (PlaylistKind::Set, "Set".to_owned(), ["A/X/1.flac", "B/Y/1.flac"].map(String::from).into()),
    );
    // Artists become their tracks.
    let artists = "SELECT artist_dir FROM artist ORDER BY name DESC";
    assert_eq!(
        convert("Artists", artists, PlaylistKind::List, &mut library).2,
        ["B/Y/1.flac", "A/X/1.flac", "A/X/2.flac"],
    );
    // One without rows is empty.
    assert!(convert("Empty", "SELECT * FROM track WHERE 0", PlaylistKind::List, &mut library).2.is_empty());

    // Other queries can read what it became.
    let from_list = "SELECT track_path FROM playlist_track WHERE playlist = 'List' ORDER BY position";
    assert_eq!(run(&mut library, from_list), tracks(&["B/Y/1.flac", "A/X/1.flac", "B/Y/1.flac"]));
}

#[test]
fn queries_that_cant_be_converted_are_left_as_they_were() {
    let (_fixture, mut library) = library();
    let file = QueryFile::create(&name("Mix"), library.data_dir()).unwrap();
    file.write(library.data_dir(), "SELECT nonsense").unwrap();
    let failed = file.convert(PlaylistKind::List, &mut library);
    assert!(matches!(failed, Err(PlaylistError::Storage(Error::Query(_)))));
    assert!(PlaylistFile::all(library.data_dir()).unwrap().is_empty());

    // A playlist with its name, which was written by hand, isn't replaced.
    file.write(library.data_dir(), "SELECT track_path FROM track").unwrap();
    let other = PlaylistFile::from_stem("MIX").unwrap();
    fs::create_dir_all(PlaylistFile::dir(library.data_dir())).unwrap();
    fs::write(other.path(library.data_dir()), "B/Y/1.flac\n").unwrap();
    let taken = file.convert(PlaylistKind::Set, &mut library);
    assert!(matches!(taken, Err(PlaylistError::Taken(NameOwner::List))));
    assert_eq!(read(&other, &mut library).2, ["B/Y/1.flac"]);
    assert_eq!(PlaylistFile::all(library.data_dir()).unwrap().len(), 1);
    assert_eq!(files_in(&library), ["Mix.sql"]);
}

#[test]
fn converting_keeps_a_chosen_image_or_asks_for_a_generated_one() {
    let (fixture, mut library) = library();
    fixture.write("A/X/cover.png", Fixture::png()).write("A/mug.png", Fixture::png());
    library.rescan().unwrap();
    library.take_image_requests();
    let playlist_files = |library: &Library| {
        let mut files: Vec<String> = fs::read_dir(PlaylistFile::dir(library.data_dir())).unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        files
    };

    let chosen = QueryFile::create(&name("Chosen"), library.data_dir()).unwrap();
    let source = fixture.data.path().join("picked.png");
    fs::write(&source, "image").unwrap();
    chosen.set_image(library.data_dir(), &source).unwrap();
    let converted = chosen.convert(PlaylistKind::Set, &mut library).unwrap();
    library.take_image_requests().make(library.root());
    assert_eq!(playlist_files(&library), ["Chosen.m3u", "Chosen.png"]);
    assert_eq!(fs::read_to_string(converted.image(library.data_dir()).unwrap()).unwrap(), "image");
    converted.delete(&mut library).unwrap();

    // One generated from artists' mugs moves, then is made again from albums' covers.
    let generated = QueryFile::create(&name("Generated"), library.data_dir()).unwrap();
    generated.write(library.data_dir(), "SELECT artist_dir FROM artist").unwrap();
    generated.run(&mut library).unwrap();
    assert!(library.take_image_requests().make(library.root()));
    generated.convert(PlaylistKind::List, &mut library).unwrap();
    assert_eq!(files_in(&library), Vec::<String>::new());
    assert_eq!(playlist_files(&library), ["Generated.generated.jpg", "Generated.m3u"]);
    let requests = library.take_image_requests();
    assert_eq!(requests.images(), [("Generated.m3u".to_owned(), vec!["A/X/cover.png"])]);
    assert!(requests.make(library.root()));
}

#[test]
fn saving_replaces_the_sql() {
    let (_fixture, mut library) = library();
    let file = QueryFile::create(&name("Edited"), library.data_dir()).unwrap();
    file.write(library.data_dir(), "SELECT artist_dir FROM artist ORDER BY name").unwrap();
    assert_eq!(file.read(library.data_dir()).unwrap(), "SELECT artist_dir FROM artist ORDER BY name");
    assert_eq!(file.run(&mut library).unwrap(), Rows::Artists(vec!["A".into(), "B".into()]));
    assert_eq!(files_in(&library), ["Edited.sql"]);
}

#[test]
fn file_names_are_checked() {
    assert!(QueryFile::from_stem("Recent plays").is_some());
    for stem in ["", "a.b", "a/b", "a:b"] {
        assert!(QueryFile::from_stem(stem).is_none(), "{stem}");
    }
}
