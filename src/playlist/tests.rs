use std::fs;

use super::{AnyPlaylistFile, List, ListFile, Listed, NameError, Playlist, PlaylistFile, PlaylistName, Set, SetFile};
use crate::{fixture::Fixture, library::Library, model::TrackPath, queue::{Enqueue, Entry}};

/// Artists Alpha (`A/X/1` and `A/X/2`) and Beta (`B/Y/1`), in that library order.
fn library() -> (Fixture, Library) {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X"), ("TRACKNUMBER", "1")])
        .track("A/X/2.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X"), ("TRACKNUMBER", "2")])
        .track("B/Y/1.flac", &[("ALBUMARTIST", "Beta"), ("ALBUM", "Y")]);
    let (library, _) = fixture.scan();
    (fixture, library)
}

fn name(name: &str) -> PlaylistName {
    PlaylistName::new(name).unwrap()
}

fn paths(paths: &[&str]) -> Vec<TrackPath> {
    paths.iter().copied().map(TrackPath::from).collect()
}

fn names(paths: &[TrackPath]) -> Vec<&str> {
    paths.iter().map(TrackPath::as_str).collect()
}

#[test]
fn names_are_single_lines() {
    assert_eq!(name("  Road Trip ").as_str(), "Road Trip");
    assert_eq!(PlaylistName::new(" \t"), Err(NameError::Empty));
    assert_eq!(PlaylistName::new("Road\nTrip"), Err(NameError::Control));
}

#[test]
fn file_names_replace_special_characters() {
    let file = ListFile::for_name(&name(r#"a*b:c<d>e?f|g"h/i.j k"#));
    assert_eq!(file.as_str(), "a_b_c_d_e_f_g_h_i_j k");
    assert_eq!(ListFile::from_stem("a_b"), Some(ListFile::for_name(&name("a.b"))));
    assert_eq!(ListFile::from_stem(""), None);
    assert_eq!(ListFile::from_stem("../a"), None);
}

#[test]
fn lists_keep_their_order_repeats_and_missing_entries() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac", "B/Y/1.flac"]);
    let file = Playlist::<List>::new(name("Road: Trip"), entries.clone())
        .write(&mut library)
        .unwrap();

    let path = file.path(library.data_dir());
    assert_eq!(path, library.data_dir().join("lists/Road_ Trip.m3u"));
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "#EXTM3U\n#PLAYLIST:Road: Trip\nB/Y/1.flac\nZ/missing.flac\nA/X/1.flac\nB/Y/1.flac\n",
    );

    let list = Playlist::read(&file, &mut library).unwrap();
    assert_eq!(list.name(), &name("Road: Trip"));
    assert_eq!(list.entries(), entries);
}

#[test]
fn sets_are_in_library_order_without_repeats() {
    let (_fixture, mut library) = library();
    let entries = paths(&[
        "B/Y/1.flac", "Z/missing.flac", "A/X/2.flac", "A/X/1.flac", "B/Y/1.flac", "M/gone.flac",
        "Z/missing.flac",
    ]);
    let mut set = Playlist::<Set>::new(name("Mix"), entries);
    let file = set.write(&mut library).unwrap();
    let arranged = ["A/X/1.flac", "A/X/2.flac", "B/Y/1.flac", "M/gone.flac", "Z/missing.flac"];
    assert_eq!(names(set.entries()), arranged);
    assert_eq!(file.path(library.data_dir()), library.data_dir().join("sets/Mix.m3u"));

    // Files written by hand are arranged when they are read.
    fs::write(file.path(library.data_dir()), "B/Y/1.flac\nA/X/1.flac\nB/Y/1.flac\n").unwrap();
    let set = Playlist::read(&file, &mut library).unwrap();
    assert_eq!(names(set.entries()), ["A/X/1.flac", "B/Y/1.flac"]);
}

#[test]
fn a_missing_name_falls_back_to_the_file_name() {
    let (_fixture, mut library) = library();
    let file = SetFile::from_stem("By Hand").unwrap();
    fs::create_dir_all(PlaylistFile::<Set>::dir(library.data_dir())).unwrap();
    fs::write(file.path(library.data_dir()), "#EXTM3U\n#PLAYLIST:\nA/X/1.flac\n").unwrap();
    assert_eq!(Playlist::read(&file, &mut library).unwrap().name(), &name("By Hand"));
}

#[test]
fn playlists_yield_their_tracks_and_report_missing_ones() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac"]);
    let list = Playlist::new(name("List"), entries.clone()).write(&mut library).unwrap();
    let set = Playlist::new(name("Set"), entries).write(&mut library).unwrap();

    let resolve = |item: Enqueue, library: &mut Library| {
        let (entry, missing) = Entry::resolve(item, library).unwrap();
        let tracks: Vec<String> = entry.unwrap().tracks().iter()
            .map(|track| track.path().to_string())
            .collect();
        (tracks, names(&missing).join(","))
    };
    assert_eq!(
        resolve(Enqueue::List { file: list, name: name("List") }, &mut library),
        (vec!["B/Y/1.flac".to_owned(), "A/X/1.flac".to_owned()], "Z/missing.flac".to_owned()),
    );
    let set = Enqueue::Set { file: set, name: name("Set") };
    assert_eq!(resolve(set.clone().shuffled(), &mut library).1, "Z/missing.flac");
    assert_eq!(
        resolve(set, &mut library),
        (vec!["A/X/1.flac".to_owned(), "B/Y/1.flac".to_owned()], "Z/missing.flac".to_owned()),
    );
}

#[test]
fn every_playlist_is_listed_by_name() {
    let (_fixture, mut library) = library();
    assert_eq!(AnyPlaylistFile::all(library.data_dir()).unwrap(), []);

    Playlist::<List>::new(name("b"), Vec::new()).write(&mut library).unwrap();
    Playlist::<Set>::new(name("A: Set"), Vec::new()).write(&mut library).unwrap();
    Playlist::<List>::new(name("A: Set"), Vec::new()).write(&mut library).unwrap();
    let data_dir = library.data_dir();
    // Not playlists.
    fs::write(data_dir.join("lists/notes.txt"), "").unwrap();
    fs::write(data_dir.join("lists/.b.m3u.new"), "").unwrap();
    // Named after its file.
    fs::write(data_dir.join("sets/C.m3u"), "A/X/1.flac\n").unwrap();

    let listed: Vec<_> = AnyPlaylistFile::all(data_dir).unwrap().into_iter()
        .map(|Listed { file, name }| (file.is_set(), file.to_string(), name.to_string()))
        .collect();
    let expected = [(false, "A_ Set", "A: Set"), (true, "A_ Set", "A: Set"), (false, "b", "b"), (true, "C", "C")];
    let expected: Vec<_> = expected.into_iter()
        .map(|(set, file, name)| (set, file.to_owned(), name.to_owned()))
        .collect();
    assert_eq!(listed, expected);
}

#[test]
fn a_missing_file_is_an_error() {
    let (_fixture, mut library) = library();
    let item = Enqueue::List { file: ListFile::from_stem("Nothing").unwrap(), name: name("Nothing") };
    assert!(Entry::resolve(item, &mut library).is_err());
}
