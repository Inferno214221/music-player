use std::{fs, path::Path};

use tempfile::TempDir;

use super::{Library, Problem, ScanReport};
use crate::model::{AlbumDir, ArtistDir};

/// A FLAC with only STREAMINFO and Vorbis comments, which is enough for the scanner.
struct Flac<'a>(&'a [(&'a str, &'a str)]);

impl Flac<'_> {
    fn bytes(&self) -> Vec<u8> {
        // Starts with an empty vendor.
        let mut body = vec![0; 4];
        body.extend((self.0.len() as u32).to_le_bytes());
        for (key, value) in self.0 {
            let text = format!("{key}={value}");
            body.extend((text.len() as u32).to_le_bytes());
            body.extend(text.as_bytes());
        }

        let mut flac = b"fLaC\x00\x00\x00\x22".to_vec();
        flac.extend(4096_u16.to_be_bytes());
        flac.extend(4096_u16.to_be_bytes());
        flac.extend([0; 6]);
        // 44.1 kHz, 2 channels, 16 bits and 88200 samples, which is 2 seconds.
        let info = (44_100_u64 << 44) | (1 << 41) | (15 << 36) | 88_200;
        flac.extend(info.to_be_bytes());
        flac.extend([0; 16]);
        flac.push(0x84);
        flac.extend(&(body.len() as u32).to_be_bytes()[1..]);
        flac.extend(body);
        flac
    }
}

struct Fixture {
    music: TempDir,
    data: TempDir,
}

impl Fixture {
    fn new() -> Self {
        Fixture { music: TempDir::new().unwrap(), data: TempDir::new().unwrap() }
    }

    fn write(&self, path: &str, contents: impl AsRef<[u8]>) -> &Self {
        let path = self.music.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        self
    }

    /// Writes a FLAC, with `extra` replacing any of the usual tags that have the same key.
    fn track(&self, path: &str, extra: &[(&str, &str)]) -> &Self {
        let usual = [
            ("TITLE", "Title"), ("ALBUM", "Album"), ("ALBUMARTIST", "Artist"), ("ARTIST", "Artist"),
        ];
        let mut tags: Vec<_> = usual.into_iter()
            .filter(|(key, _)| !extra.iter().any(|(other, _)| key == other))
            .collect();
        tags.extend(extra);
        self.write(path, Flac(&tags).bytes())
    }

    fn open(&self) -> Library {
        Library::open(self.music.path(), self.data.path()).unwrap()
    }

    fn scan(&self) -> (Library, ScanReport) {
        let mut library = self.open();
        let report = library.rescan().unwrap();
        (library, report)
    }
}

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
fn finds_artwork_with_fallbacks() {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[])
        .write("A/text.png", "")
        .write("A/X/cover.jpg", "");
    let (mut library, _) = fixture.scan();
    let artist = &library.artists().unwrap()[0];
    let text = Path::new("A/text.png");
    for image in [artist.stylised_name(), artist.icon(), artist.mug()] {
        assert_eq!(image.unwrap().as_path(), text);
    }
    assert_eq!(artist.background(), None);
    let cover = library.albums(artist.dir()).unwrap()[0].cover().unwrap().to_path_buf();
    assert_eq!(cover, Path::new("A/X/cover.jpg"));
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
fn reopening_keeps_rows_unless_the_version_differs() {
    use diesel::{Connection, SqliteConnection, connection::SimpleConnection};

    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[]);
    drop(fixture.scan());
    assert_eq!(album(&mut fixture.open(), "A/X").len(), 1);

    let name = fixture.music.path().file_name().unwrap();
    let path = fixture.data.path().join(name).join("library.sqlite");
    SqliteConnection::establish(path.to_str().unwrap()).unwrap()
        .batch_execute("DROP TABLE tracklist_track; PRAGMA user_version = 2;")
        .unwrap();
    assert_eq!(album(&mut fixture.open(), "A/X").len(), 0);
    fixture.scan();
}
