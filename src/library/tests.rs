use std::{fs, path::Path};

use lofty::tag::ItemKey;

use super::{AlbumKey, ArtistKey, Library, Problem, SortBy, Sorting, TagError};
use crate::{fixture::{Fixture, Wav}, history::History, model::{AlbumDir, ArtistDir}};

fn album(library: &mut Library, dir: &str) -> Vec<String> {
    library.tracks(&AlbumDir::from(dir)).unwrap()
        .iter()
        .map(|track| track.path().to_string())
        .collect()
}

#[test]
fn reads_track_details() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("TITLE", "Name"), ("TRACKNUMBER", "0"), ("DATE", "1967-08")])
        .write("A/X/X.m3u", "1.flac");
    let (mut library, report) = fixture.scan();
    assert!(report.problems.is_empty(), "{report}");
    let track = library.track(&"A/X/1.flac".into()).unwrap().unwrap();
    assert_eq!(track.title().as_str(), "Name");
    assert_eq!(track.duration().as_millis(), 2000);
    assert_eq!((track.disc_number(), track.track_number()), (None, Some(0)));
    let albums = library.albums(&ArtistDir::from("A")).unwrap();
    assert_eq!(albums[0].original_date().unwrap().to_string(), "1967-08");
}

#[test]
fn orders_artists_by_sort_name_ignoring_case() {
    let fixture = Fixture::new();
    for (dir, name, sort_name) in [("1", "The C", "C, The"), ("2", "b", "b"), ("3", "A", "A")] {
        fixture.track(&format!("{dir}/X/1.flac"), &[
            ("ALBUMARTIST", name), ("ALBUMARTISTSORT", sort_name),
        ]);
    }
    let (mut library, _) = fixture.scan();
    let names: Vec<_> = library.artists().unwrap().iter().map(|a| a.name().to_string()).collect();
    assert_eq!(names, ["A", "b", "The C"]);
    let tracks: Vec<_> = library.all_tracks().unwrap()
        .iter()
        .map(|track| track.path().to_string())
        .collect();
    assert_eq!(tracks, ["3/X/1.flac", "2/X/1.flac", "1/X/1.flac"]);
}

#[test]
fn orders_albums_by_original_date_else_date_then_title() {
    let fixture = Fixture::new();
    fixture.track("A/1/1.flac", &[("ALBUM", "D"), ("ORIGINALDATE", "1990"), ("DATE", "1960")])
        .track("A/2/1.flac", &[("ALBUM", "C"), ("DATE", "1980-05")])
        .track("A/3/1.flac", &[("ALBUM", "B"), ("DATE", "1980-05")])
        .track("A/4/1.flac", &[("ALBUM", "A"), ("DATE", "1980-06-01")]);
    let (mut library, _) = fixture.scan();
    let titles: Vec<_> = library.albums(&ArtistDir::from("A")).unwrap()
        .iter()
        .map(|album| album.title().to_string())
        .collect();
    assert_eq!(titles, ["B", "C", "A", "D"]);
}

#[test]
fn orders_all_albums_by_artist_then_date() {
    let fixture = Fixture::new();
    fixture.track("1/X/1.flac", &[("ALBUMARTIST", "B"), ("ALBUM", "X"), ("DATE", "1970")])
        .track("1/Y/1.flac", &[("ALBUMARTIST", "B"), ("ALBUM", "Y"), ("DATE", "1960")])
        .track("2/Z/1.flac", &[("ALBUMARTIST", "a"), ("ALBUM", "Z"), ("DATE", "1990")]);
    let (mut library, _) = fixture.scan();
    let albums: Vec<_> = library.all_albums().unwrap()
        .iter()
        .map(|(album, artist)| format!("{} {}", artist.name(), album.title()))
        .collect();
    assert_eq!(albums, ["a Z", "B Y", "B X"]);
}

/// Artists A, B and C, with one, three and two albums, of which B's are the latest. Only C has been
/// played, and only after A.
fn sortable() -> (Fixture, Library) {
    let fixture = Fixture::new();
    for (path, artist, album, date) in [
        ("A/X/1.flac", "A", "X", "1990"),
        ("B/X/1.flac", "B", "X", "2000"),
        ("B/Y/1.flac", "B", "Y", "2001"),
        ("B/Z/1.flac", "B", "Z", "2002"),
        ("C/X/1.flac", "C", "X", "1980"),
        ("C/Y/1.flac", "C", "Y", "1981"),
    ] {
        fixture.track(path, &[("ALBUMARTIST", artist), ("ALBUM", album), ("DATE", date)]);
    }
    let (mut library, _) = fixture.scan();
    let mut history = History::open(library.data_dir()).unwrap();
    for path in ["A/X/1.flac", "C/Y/1.flac"] {
        history.record(&path.into()).unwrap();
    }
    library.attach_history().unwrap();
    (fixture, library)
}

fn sorted_artists(library: &mut Library, primary: SortBy<ArtistKey>) -> Vec<String> {
    let sorting = Sorting { primary, ..Sorting::default() };
    library.sorted_artists(sorting).unwrap().iter().map(|artist| artist.name().to_string()).collect()
}

#[test]
fn sorts_artists_by_each_key() {
    let (_fixture, mut library) = sortable();
    for (key, expected) in [
        (ArtistKey::Name, ["A", "B", "C"]),
        (ArtistKey::FirstRelease, ["C", "A", "B"]),
        (ArtistKey::AlbumCount, ["B", "C", "A"]),
        (ArtistKey::TrackCount, ["B", "C", "A"]),
        // B has never been played, so it comes last either way.
        (ArtistKey::RecentlyPlayed, ["C", "A", "B"]),
    ] {
        assert_eq!(sorted_artists(&mut library, SortBy::new(key)), expected, "{key:?}");
    }
    let reversed = SortBy { descending: false, ..SortBy::new(ArtistKey::RecentlyPlayed) };
    assert_eq!(sorted_artists(&mut library, reversed), ["A", "C", "B"]);
}

#[test]
fn sorts_an_artists_albums() {
    let (_fixture, mut library) = sortable();
    let mut titles = |primary| -> Vec<String> {
        let sorting = Sorting { primary, secondary: SortBy::new(AlbumKey::Title) };
        library.sorted_albums_of(&ArtistDir::from("C"), sorting).unwrap()
            .iter()
            .map(|album| album.title().to_string())
            .collect()
    };
    assert_eq!(titles(SortBy::new(AlbumKey::Release)), ["X", "Y"]);
    // Only Y has been played, so X comes last.
    assert_eq!(titles(SortBy::new(AlbumKey::RecentlyPlayed)), ["Y", "X"]);
    assert_eq!(titles(SortBy { descending: true, ..SortBy::new(AlbumKey::Title) }), ["Y", "X"]);
}

#[test]
fn breaks_ties_with_the_secondary_sort_then_library_order() {
    let (_fixture, mut library) = sortable();
    let titles = |library: &mut Library, sorting| -> Vec<String> {
        library.sorted_albums(sorting).unwrap()
            .iter()
            .map(|(album, artist)| format!("{} {}", artist.name(), album.title()))
            .collect()
    };
    // Every album has one track, so the secondary sort decides.
    let by_tracks = SortBy::new(AlbumKey::TrackCount);
    let sorting = Sorting { primary: by_tracks, secondary: SortBy::new(AlbumKey::Title) };
    assert_eq!(titles(&mut library, sorting), ["A X", "B X", "C X", "B Y", "C Y", "B Z"]);
    // Every album ties, so library order decides.
    let sorting = Sorting { primary: by_tracks, secondary: by_tracks };
    assert_eq!(titles(&mut library, sorting), ["A X", "B X", "B Y", "B Z", "C X", "C Y"]);
}

#[test]
fn orders_tracks_by_disc_then_number() {
    let fixture = Fixture::new();
    fixture.track("A/X/a.flac", &[("DISCNUMBER", "2"), ("TRACKNUMBER", "1")])
        .track("A/X/b.flac", &[("DISCNUMBER", "1"), ("TRACKNUMBER", "10")])
        .track("A/X/c.flac", &[("DISCNUMBER", "1"), ("TRACKNUMBER", "9")])
        .track("A/X/d.flac", &[("DISCNUMBER", "1"), ("TRACKNUMBER", "0")]);
    let (mut library, _) = fixture.scan();
    assert_eq!(album(&mut library, "A/X"), ["d", "c", "b", "a"].map(|n| format!("A/X/{n}.flac")));
}

#[test]
fn loads_tracklists() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .track("A/X/2.flac", &[])
        .track("A/X/hidden.flac", &[])
        .write("A/X/Other.m3u", "hidden.flac\n1.flac\nmissing.flac\n")
        .write("A/X/X.m3u", "#EXTM3U\n2.flac\n1.flac\n");
    let (mut library, report) = fixture.scan();
    let dir = AlbumDir::from("A/X");
    let tracklists = library.tracklists(&dir).unwrap();
    let names: Vec<_> = tracklists.iter().map(|t| (t.name().as_str(), t.is_default())).collect();
    assert_eq!(names, [("X", true), ("Other", false)]);
    assert_eq!(library.default_tracklist(&dir).unwrap().as_ref(), Some(&tracklists[0]));

    let mut paths = |index: usize| -> Vec<_> {
        library.tracklist_tracks(tracklists[index].path()).unwrap()
            .iter()
            .map(|track| track.path().to_string())
            .collect()
    };
    assert_eq!(paths(0), ["A/X/2.flac", "A/X/1.flac"]);
    assert_eq!(paths(1), ["A/X/hidden.flac", "A/X/1.flac"]);
    assert_eq!(album(&mut library, "A/X").len(), 3);
    assert!(matches!(
        report.problems.as_slice(),
        [Problem::UnresolvedEntry { entry, .. }] if entry == "missing.flac",
    ));
}

#[test]
fn links_the_default_tracklist_to_the_first_with_the_same_tracks() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUM", "X")])
        .track("A/X/2.flac", &[("ALBUM", "X")])
        .write("A/X/X.m3u", "1.flac\n2.flac\n")
        .write("A/X/C.m3u", "1.flac\n2.flac\n")
        .write("A/X/B.m3u", "#EXTM3U\n1.flac\nmissing.flac\n2.flac\n")
        .write("A/X/Reversed.m3u", "2.flac\n1.flac\n")
        .track("A/Y/1.flac", &[("ALBUM", "Y")])
        .track("A/Y/2.flac", &[("ALBUM", "Y")])
        .write("A/Y/Y.m3u", "1.flac\n2.flac\n")
        .write("A/Y/Reversed.m3u", "2.flac\n1.flac\n");
    let (mut library, _) = fixture.scan();
    let mut same_as = |dir: &str| -> Vec<_> {
        library.tracklists(&AlbumDir::from(dir)).unwrap()
            .iter()
            .map(|t| (t.name().to_string(), t.same_as().map(ToString::to_string)))
            .collect()
    };
    let none = None::<String>;
    assert_eq!(same_as("A/X"), [
        ("X".to_owned(), Some("A/X/B.m3u".to_owned())),
        ("B".to_owned(), none.clone()),
        ("C".to_owned(), none.clone()),
        ("Reversed".to_owned(), none.clone()),
    ]);
    assert_eq!(same_as("A/Y"), [("Y".to_owned(), none.clone()), ("Reversed".to_owned(), none)]);
}

#[test]
fn counts_the_default_tracklist_else_every_track() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUM", "X")])
        .track("A/X/hidden.flac", &[("ALBUM", "X")])
        .write("A/X/X.m3u", "1.flac\nmissing.flac\n")
        .track("A/Y/1.flac", &[("ALBUM", "Y")])
        .track("A/Y/2.flac", &[("ALBUM", "Y")]);
    let (mut library, _) = fixture.scan();
    let counts: Vec<_> = library.albums(&ArtistDir::from("A")).unwrap()
        .iter()
        .map(|album| (album.title().to_string(), album.track_count()))
        .collect();
    assert_eq!(counts, [("X".to_owned(), 1), ("Y".to_owned(), 2)]);
}

#[test]
fn skips_and_reports_bad_tracks() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .track("A/X/2.flac", &[("TITLE", "")])
        .write("A/X/3.flac", "not a FLAC")
        .write("A/X/4.mp3", "not an MP3")
        .write("A/X/X.m3u", "1.flac\n");
    let (mut library, report) = fixture.scan();
    assert_eq!(album(&mut library, "A/X"), ["A/X/1.flac"]);
    assert_eq!(report.problems.len(), 3, "{report}");
    assert!(report.problems.iter().all(|problem| matches!(problem, Problem::Tags { .. })));
}

#[test]
fn reads_wavs_from_their_id3v2_chunk_only() {
    let fixture = Fixture::new();
    fixture.wav_track("A/X/1.wav", |tag| {
        tag.insert_text(ItemKey::TrackTitle, "Name".to_owned());
        tag.insert_text(ItemKey::TrackNumber, "3".to_owned());
    })
        .write("A/X/2.wav", Wav::bytes())
        .write("A/X/X.m3u", "1.wav\n");
    let (mut library, report) = fixture.scan();
    assert!(
        matches!(
            report.problems.as_slice(),
            [Problem::Tags { track, error: TagError::NoTags }] if track.as_str() == "A/X/2.wav",
        ),
        "{report}",
    );
    let track = library.track(&"A/X/1.wav".into()).unwrap().unwrap();
    assert_eq!(track.title().as_str(), "Name");
    assert_eq!(track.track_number(), Some(3));
    assert_eq!(track.duration().as_millis(), 1000);
}

#[test]
fn reports_disagreements_and_uses_the_first() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .track("A/X/2.flac", &[("ALBUM", "Another"), ("DATE", "1967"), ("ALBUMARTIST", "Else")])
        .write("A/X/X.m3u", "1.flac\n2.flac\n");
    let (mut library, report) = fixture.scan();
    // Title, date, artist's name, and the sort name that falls back to it.
    assert_eq!(report.problems.len(), 4, "{report}");
    let albums = library.albums(&ArtistDir::from("A")).unwrap();
    assert_eq!((albums.len(), albums[0].title().as_str()), (1, "Album"));
    assert_eq!(library.artists().unwrap()[0].name().as_str(), "Artist");
}

#[test]
fn reports_albums_with_the_same_title_and_artist() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .track("A/Y/1.flac", &[])
        .write("A/X/X.m3u", "1.flac")
        .write("A/Y/Y.m3u", "1.flac");
    let (mut library, report) = fixture.scan();
    assert!(matches!(report.problems.as_slice(), [Problem::SameAlbum { .. }]), "{report}");
    assert_eq!(library.albums(&ArtistDir::from("A")).unwrap().len(), 2);
}

#[test]
fn reports_unusual_layouts() {
    let fixture = Fixture::new();
    fixture.track("root.flac", &[])
        .track("A/artist.flac", &[])
        .track("A/X/1.flac", &[])
        .track("A/X/deeper/1.flac", &[])
        .write("A/Empty/cover.jpg", "")
        .write("notes.txt", "");
    std::os::unix::fs::symlink("nowhere", fixture.music.path().join("A/broken")).unwrap();
    let (_, report) = fixture.scan();
    let count = |matching: fn(&Problem) -> bool| {
        report.problems.iter().filter(|problem| matching(problem)).count()
    };
    assert_eq!(count(|p| matches!(p, Problem::Misplaced { .. })), 3, "{report}");
    assert_eq!(count(|p| matches!(p, Problem::NoTracks { .. })), 1, "{report}");
    assert_eq!(count(|p| matches!(p, Problem::NoDefaultTracklist { .. })), 1, "{report}");
    assert_eq!(count(|p| matches!(p, Problem::Unreadable { .. })), 1, "{report}");
    assert_eq!(report.problems.len(), 6, "{report}");
}

#[test]
fn skips_hidden_directories_without_reporting_them() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .write("A/X/X.m3u", "1.flac")
        .track(".hidden/X/1.flac", &[])
        .track("A/.hidden/1.flac", &[])
        .write("A/X/.hidden/notes.txt", "");
    let (mut library, report) = fixture.scan();
    assert!(report.problems.is_empty(), "{report}");
    assert_eq!(library.artists().unwrap().len(), 1);
    assert_eq!(album(&mut library, "A/X").len(), 1);
}

#[test]
fn finds_artwork_with_fallbacks() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .write("A/text.png", "")
        .write("A/X/cover.jpg", "");
    let (mut library, _) = fixture.scan();
    let artist = &library.artists().unwrap()[0];
    let text = Path::new("A/text.png");
    for image in [artist.stylised_name(), artist.icon()] {
        assert_eq!(image.unwrap().as_path(), text);
    }
    // A mug doesn't fall back to the icon, but to the placeholder.
    assert_eq!(artist.mug(), None);
    assert_eq!(artist.background(), None);
    let album = &library.albums(artist.dir()).unwrap()[0];
    assert_eq!(album.cover().unwrap().as_path(), Path::new("A/X/cover.jpg"));
    assert_eq!(album.background(), None);
}

#[test]
fn photos_may_be_pngs_but_jpegs_are_preferred() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUMARTIST", "A")])
        .track("B/Y/1.flac", &[("ALBUMARTIST", "B")])
        .write("A/X/cover.png", "")
        .write("A/mug.png", "")
        .write("A/bg.jpg", "")
        .write("A/bg.png", "")
        .write("A/X/bg.png", "")
        .write("B/text.jpg", "")
        .write("B/icon.jpg", "");
    let (mut library, _) = fixture.scan();
    let artists = library.artists().unwrap();
    let path = |image: Option<&crate::model::PathBuf>| image.map(|image| image.as_path().to_owned());
    let a = &artists[0];
    assert_eq!(path(a.mug()), Some("A/mug.png".into()));
    assert_eq!(path(a.background()), Some("A/bg.jpg".into()));
    let album = &library.albums(a.dir()).unwrap()[0];
    assert_eq!(path(album.cover()), Some("A/X/cover.png".into()));
    assert_eq!(path(album.background()), Some("A/X/bg.png".into()));
    // Images that need transparency are only PNGs.
    let b = &artists[1];
    assert_eq!((path(b.stylised_name()), path(b.icon()), path(b.mug())), (None, None, None));
}

#[test]
fn rescans_replace_every_row() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[]).track("A/X/2.flac", &[]).write("A/X/X.m3u", "1.flac\n2.flac");
    let (mut library, _) = fixture.scan();
    fs::remove_file(fixture.music.path().join("A/X/1.flac")).unwrap();
    let report = library.rescan().unwrap();
    assert_eq!((report.tracks, report.problems.len()), (1, 1));
    assert_eq!(album(&mut library, "A/X"), ["A/X/2.flac"]);
}

#[test]
fn keeps_rows_when_the_root_is_unreadable() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[]);
    let (mut library, _) = fixture.scan();
    fs::remove_dir_all(fixture.music.path()).unwrap();
    assert!(library.rescan().is_err());
    assert_eq!(album(&mut library, "A/X").len(), 1);
}

#[test]
fn keeps_its_files_within_the_root_which_it_never_creates() {
    let fixture = Fixture::new();
    let library = fixture.open();
    assert_eq!(library.data_dir(), fixture.music.path().join(".music-player"));
    assert!(library.data_dir().join("library.sqlite").exists());

    let missing = fixture.data.path().join("missing");
    assert!(Library::open(&missing).is_err());
    assert!(!missing.exists());
}

#[test]
fn deleting_its_data_leaves_the_music() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[]);
    drop(fixture.scan());
    Library::delete_data(fixture.music.path()).unwrap();
    assert!(!fixture.music.path().join(".music-player").exists());
    assert!(fixture.music.path().join("A/X/1.flac").exists());
    // There's nothing left to delete.
    Library::delete_data(fixture.music.path()).unwrap();
}

#[test]
fn reopening_keeps_rows_unless_the_version_differs() {
    use diesel::{Connection, SqliteConnection, connection::SimpleConnection};

    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[]);
    drop(fixture.scan());
    assert_eq!(album(&mut fixture.open(), "A/X").len(), 1);

    let path = fixture.music.path().join(".music-player/library.sqlite");
    SqliteConnection::establish(path.to_str().unwrap()).unwrap()
        .batch_execute("DROP TABLE tracklist_track; PRAGMA user_version = 2;")
        .unwrap();
    assert_eq!(album(&mut fixture.open(), "A/X").len(), 0);
    fixture.scan();
}
