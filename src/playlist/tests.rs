use std::fs;

use super::{Added, AnyPlaylist, EntryRef, List, Listed, NameError, NameOwner, Playlist, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName, Removal, Set, UnknownType};
use crate::{artwork::CoverGrid, fixture::Fixture, library::Library, model::TrackPath, query::Rows, queue::{Enqueue, Entry, Warning}};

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

fn names_of(entry: &Entry) -> Vec<&str> {
    entry.tracks().iter().map(|track| track.path().as_str()).collect()
}

/// Writes a file by hand, as a user might.
fn write_by_hand(library: &Library, stem: &str, text: &str) -> PlaylistFile {
    let file = PlaylistFile::from_stem(stem).unwrap();
    fs::create_dir_all(PlaylistFile::dir(library.data_dir())).unwrap();
    fs::write(file.path(library.data_dir()), text).unwrap();
    file
}

/// The kind, name and entries of a playlist, as read from its file, which must have a known type.
fn read(file: &PlaylistFile, library: &mut Library) -> (PlaylistKind, String, Vec<String>) {
    let (playlist, unknown) = file.read(library).unwrap();
    assert_eq!(unknown, None);
    let entries = match &playlist {
        AnyPlaylist::List(list) => list.entries(),
        AnyPlaylist::Set(set) => set.entries(),
    };
    let entries = entries.iter().map(TrackPath::to_string).collect();
    (playlist.kind(), playlist.name().to_string(), entries)
}

#[test]
fn names_are_single_lines() {
    assert_eq!(name("  Road Trip ").as_str(), "Road Trip");
    assert_eq!(PlaylistName::new(" \t"), Err(NameError::Empty));
    assert_eq!(PlaylistName::new("Road\nTrip"), Err(NameError::Control));
}

#[test]
fn file_names_replace_special_characters() {
    let file = PlaylistFile::for_name(&name(r#"a*b:c<d>e?f|g"h/i.j k"#));
    assert_eq!(file.as_str(), "a_b_c_d_e_f_g_h_i_j k");
    assert_eq!(PlaylistFile::from_stem("a_b"), Some(PlaylistFile::for_name(&name("a.b"))));
    assert_eq!(PlaylistFile::from_stem(""), None);
    assert_eq!(PlaylistFile::from_stem("../a"), None);
}

#[test]
fn lists_keep_their_order_repeats_and_missing_entries_without_a_type() {
    let (_fixture, mut library) = library();
    let entries = ["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac", "B/Y/1.flac"];
    let file = Playlist::<List>::new(name("Road: Trip"), paths(&entries))
        .write(&mut library)
        .unwrap();

    let path = file.path(library.data_dir());
    assert_eq!(path, library.data_dir().join("playlists/Road_ Trip.m3u"));
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "#EXTM3U\n#PLAYLIST:Road: Trip\nB/Y/1.flac\nZ/missing.flac\nA/X/1.flac\nB/Y/1.flac\n",
    );
    assert_eq!(read(&file, &mut library), (PlaylistKind::List, "Road: Trip".to_owned(), entries.map(String::from).into()));
}

#[test]
fn sets_say_so_and_are_in_library_order_without_repeats() {
    let (_fixture, mut library) = library();
    let entries = paths(&[
        "B/Y/1.flac", "Z/missing.flac", "A/X/2.flac", "A/X/1.flac", "B/Y/1.flac", "M/gone.flac",
        "Z/missing.flac",
    ]);
    let mut set = Playlist::<Set>::new(name("Mix"), entries);
    let file = set.write(&mut library).unwrap();
    let arranged = ["A/X/1.flac", "A/X/2.flac", "B/Y/1.flac", "M/gone.flac", "Z/missing.flac"];
    assert_eq!(names(set.entries()), arranged);
    assert_eq!(
        fs::read_to_string(file.path(library.data_dir())).unwrap(),
        format!("#EXTM3U\n#PLAYLIST:Mix\n#PLAYLISTTYPE:Set\n{}\n", arranged.join("\n")),
    );
    assert_eq!(read(&file, &mut library), (PlaylistKind::Set, "Mix".to_owned(), arranged.map(String::from).into()));
}

#[test]
fn files_written_by_hand_are_arranged_as_their_type() {
    let (_fixture, mut library) = library();
    let text = "B/Y/1.flac\nA/X/1.flac\nB/Y/1.flac\n";
    let set = write_by_hand(&library, "Set", &format!("#PLAYLISTTYPE: set\n{text}"));
    assert_eq!(read(&set, &mut library).2, ["A/X/1.flac", "B/Y/1.flac"]);
    for directive in ["", "#PLAYLISTTYPE:List\n", "#PLAYLISTTYPE: list \n"] {
        let list = write_by_hand(&library, "List", &format!("{directive}{text}"));
        assert_eq!(read(&list, &mut library), (PlaylistKind::List, "List".to_owned(), vec![
            "B/Y/1.flac".to_owned(), "A/X/1.flac".to_owned(), "B/Y/1.flac".to_owned(),
        ]));
    }
}

#[test]
fn an_unrecognised_type_is_reported_and_read_as_a_list() {
    let (_fixture, mut library) = library();
    let file = write_by_hand(&library, "Odd", "#PLAYLISTTYPE: Sett\nB/Y/1.flac\nA/X/1.flac\n");
    let unknown = UnknownType { file: file.clone(), value: "Sett".into() };

    let (playlist, reported) = file.read(&mut library).unwrap();
    assert_eq!(playlist.kind(), PlaylistKind::List);
    assert_eq!(reported.as_ref(), Some(&unknown));
    assert_eq!(PlaylistFile::all(library.data_dir()).unwrap()[0].kind, PlaylistKind::List);

    let item = Enqueue::List { file, name: name("Odd") };
    let (entry, warnings) = Entry::resolve(item, &mut library).unwrap();
    assert_eq!(names_of(&entry.unwrap()), ["B/Y/1.flac", "A/X/1.flac"]);
    assert_eq!(warnings, [Warning::UnknownType(unknown)]);
}

#[test]
fn a_missing_name_falls_back_to_the_file_name() {
    let (_fixture, mut library) = library();
    let file = write_by_hand(&library, "By Hand", "#EXTM3U\n#PLAYLIST:\nA/X/1.flac\n");
    assert_eq!(read(&file, &mut library).1, "By Hand");
}

#[test]
fn a_list_and_a_set_cannot_share_a_name() {
    let (_fixture, mut library) = library();
    let list = Playlist::<List>::new(name("Mix"), paths(&["A/X/1.flac"])).write(&mut library).unwrap();
    let set = Playlist::<Set>::new(name("Mix"), paths(&["B/Y/1.flac"])).write(&mut library).unwrap();
    assert_eq!(list, set);
    assert_eq!(read(&list, &mut library), (PlaylistKind::Set, "Mix".to_owned(), vec!["B/Y/1.flac".to_owned()]));
}

#[test]
fn playlists_yield_their_tracks_and_report_missing_ones() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac"]);
    let list = Playlist::<List>::new(name("List"), entries.clone()).write(&mut library).unwrap();
    let set = Playlist::<Set>::new(name("Set"), entries).write(&mut library).unwrap();

    let missing = vec![Warning::Missing("Z/missing.flac".into())];
    let resolve = |item: Enqueue, library: &mut Library| {
        let (entry, warnings) = Entry::resolve(item, library).unwrap();
        let tracks: Vec<String> = names_of(&entry.unwrap()).into_iter().map(String::from).collect();
        (tracks, warnings)
    };
    assert_eq!(
        resolve(Enqueue::List { file: list, name: name("List") }, &mut library),
        (vec!["B/Y/1.flac".to_owned(), "A/X/1.flac".to_owned()], missing.clone()),
    );
    let set = Enqueue::Set { file: set, name: name("Set") };
    assert_eq!(resolve(set.clone().shuffled(), &mut library).1, missing);
    assert_eq!(
        resolve(set, &mut library),
        (vec!["A/X/1.flac".to_owned(), "B/Y/1.flac".to_owned()], missing),
    );
}

#[test]
fn every_playlist_is_listed_by_name() {
    let (_fixture, mut library) = library();
    assert_eq!(PlaylistFile::all(library.data_dir()).unwrap(), []);

    Playlist::<List>::new(name("b"), Vec::new()).write(&mut library).unwrap();
    Playlist::<Set>::new(name("A: Set"), Vec::new()).write(&mut library).unwrap();
    // Named after its file.
    write_by_hand(&library, "C", "A/X/1.flac\n");
    let dir = PlaylistFile::dir(library.data_dir());
    // Not playlists.
    fs::write(dir.join("notes.txt"), "").unwrap();
    fs::write(dir.join(".b.m3u.new"), "").unwrap();

    let listed: Vec<_> = PlaylistFile::all(library.data_dir()).unwrap().into_iter()
        .map(|Listed { file, name, kind }| (kind, file.to_string(), name.to_string()))
        .collect();
    let expected = [
        (PlaylistKind::Set, "A_ Set", "A: Set"),
        (PlaylistKind::List, "b", "b"),
        (PlaylistKind::List, "C", "C"),
    ];
    let expected: Vec<_> = expected.into_iter()
        .map(|(kind, file, name)| (kind, file.to_owned(), name.to_owned()))
        .collect();
    assert_eq!(listed, expected);
}

/// The stems of the files in the playlists' directory, sorted.
fn files_in(library: &Library) -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(PlaylistFile::dir(library.data_dir())).unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    files
}

fn is_taken(result: Result<PlaylistFile, PlaylistError>, by: NameOwner) -> bool {
    matches!(result, Err(PlaylistError::Taken(owner)) if owner == by)
}

#[test]
fn playlists_are_created_empty_unless_the_name_is_taken() {
    let (_fixture, mut library) = library();
    let set = Playlist::<Set>::create(name("Road: Trip"), &mut library).unwrap();
    assert_eq!(read(&set, &mut library), (PlaylistKind::Set, "Road: Trip".to_owned(), vec![]));

    // The same file name, ignoring case.
    assert!(is_taken(Playlist::<List>::create(name("road? trip"), &mut library), NameOwner::Set));
    assert_eq!(files_in(&library), ["Road_ Trip.m3u"]);
}

#[test]
fn renaming_moves_the_file_and_image() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac"]);
    let file = Playlist::<Set>::new(name("Old"), entries).write(&mut library).unwrap();
    let image = write_by_hand(&library, "picture", "").path(library.data_dir()).with_extension("png");
    fs::write(&image, "png").unwrap();
    file.set_image(library.data_dir(), &image).unwrap();

    let renamed = file.rename(name("New: Name"), &mut library).unwrap();
    assert_eq!(renamed.as_str(), "New_ Name");
    assert_eq!(
        read(&renamed, &mut library),
        (PlaylistKind::Set, "New: Name".to_owned(), vec![
            "A/X/1.flac".to_owned(), "B/Y/1.flac".to_owned(), "Z/missing.flac".to_owned(),
        ]),
    );
    assert_eq!(files_in(&library), ["New_ Name.m3u", "New_ Name.png", "picture.m3u", "picture.png"]);
    assert_eq!(fs::read_to_string(renamed.image(library.data_dir()).unwrap()).unwrap(), "png");
}

#[test]
fn renaming_can_change_only_the_case_or_keep_the_name() {
    let (_fixture, mut library) = library();
    let file = Playlist::<List>::create(name("mix"), &mut library).unwrap();
    let same = file.rename(name("mix"), &mut library).unwrap();
    assert_eq!(same, file);
    let upper = file.rename(name("Mix"), &mut library).unwrap();
    assert_eq!(read(&upper, &mut library).1, "Mix");
    assert_eq!(files_in(&library), ["Mix.m3u"]);
}

#[test]
fn converting_keeps_the_name_and_file_and_arranges_the_entries() {
    let (_fixture, mut library) = library();
    // Not the file that its name would give it.
    let file = write_by_hand(
        &library,
        "By Hand",
        "#EXTM3U\n#PLAYLIST:Mix\nZ/missing.flac\nB/Y/1.flac\nA/X/1.flac\nB/Y/1.flac\n",
    );
    let arranged = ["A/X/1.flac", "B/Y/1.flac", "Z/missing.flac"].map(String::from).to_vec();

    file.convert(PlaylistKind::Set, &mut library).unwrap();
    assert_eq!(read(&file, &mut library), (PlaylistKind::Set, "Mix".to_owned(), arranged.clone()));
    // Its order as a Set is kept.
    file.convert(PlaylistKind::List, &mut library).unwrap();
    assert_eq!(read(&file, &mut library), (PlaylistKind::List, "Mix".to_owned(), arranged));
    assert_eq!(files_in(&library), ["By Hand.m3u"]);
}

#[test]
fn converting_to_the_same_kind_changes_nothing() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "A/X/1.flac", "B/Y/1.flac"]);
    let file = Playlist::<List>::new(name("Mix"), entries).write(&mut library).unwrap();
    let before = read(&file, &mut library);
    file.convert(PlaylistKind::List, &mut library).unwrap();
    assert_eq!(read(&file, &mut library), before);
}

#[test]
fn renaming_onto_another_playlist_is_refused() {
    let (_fixture, mut library) = library();
    Playlist::<List>::create(name("Taken"), &mut library).unwrap();
    let file = Playlist::<List>::create(name("Mine"), &mut library).unwrap();
    assert!(is_taken(file.rename(name("TAKEN"), &mut library), NameOwner::List));
    assert_eq!(files_in(&library), ["Mine.m3u", "Taken.m3u"]);
}

#[test]
fn images_are_replaced_and_removed_with_their_playlists() {
    let (_fixture, mut library) = library();
    let file = Playlist::<List>::create(name("Mix"), &mut library).unwrap();
    let data_dir = library.data_dir();
    assert_eq!(file.image(data_dir), None);

    let source = data_dir.join("source.JPEG");
    fs::write(&source, "jpeg").unwrap();
    let svg = data_dir.join("source.svg");
    fs::write(&svg, "svg").unwrap();
    let text = data_dir.join("source.txt");
    fs::write(&text, "text").unwrap();

    assert_eq!(file.set_image(data_dir, &source).unwrap(), PlaylistFile::dir(data_dir).join("Mix.jpg"));
    assert_eq!(file.set_image(data_dir, &svg).unwrap(), PlaylistFile::dir(data_dir).join("Mix.svg"));
    assert!(matches!(file.set_image(data_dir, &text), Err(PlaylistError::UnsupportedImage(_))));
    assert_eq!(files_in(&library), ["Mix.m3u", "Mix.svg"]);

    file.remove_image(&mut library).unwrap();
    assert_eq!(files_in(&library), ["Mix.m3u"]);
    let data_dir = library.data_dir();
    file.set_image(data_dir, &source).unwrap();
    file.delete(&mut library).unwrap();
    assert_eq!(files_in(&library), Vec::<String>::new());
}

#[test]
fn generated_images_give_way_to_chosen_ones_and_move_with_their_playlists() {
    let (_fixture, mut library) = library();
    let file = Playlist::<List>::create(name("Mix"), &mut library).unwrap();
    let (data_dir, root) = (library.data_dir(), library.root());
    image::RgbImage::new(100, 100).save(root.join("A/X/cover.jpg")).unwrap();
    let grid = CoverGrid::new(["A/X/cover.jpg"]);
    assert_eq!(file.generated_image(data_dir), None);

    assert!(file.generate_image(data_dir, &grid, root).unwrap());
    assert!(!file.generate_image(data_dir, &grid, root).unwrap());
    assert_eq!(file.generated_image(data_dir), Some(PlaylistFile::dir(data_dir).join("Mix.generated.jpg")));
    // It's never taken for a chosen image.
    assert_eq!(file.image(data_dir), None);

    let file = file.rename(name("Road Trip"), &mut library).unwrap();
    let (data_dir, root) = (library.data_dir(), library.root());
    assert_eq!(files_in(&library), ["Road Trip.generated.jpg", "Road Trip.m3u"]);

    // Choosing an image removes it, and none is made while there is one.
    let source = data_dir.join("source.png");
    fs::write(&source, "png").unwrap();
    file.set_image(data_dir, &source).unwrap();
    assert_eq!(files_in(&library), ["Road Trip.m3u", "Road Trip.png"]);
    assert!(!file.generate_image(data_dir, &grid, root).unwrap());
    assert_eq!(files_in(&library), ["Road Trip.m3u", "Road Trip.png"]);

    // Removing the chosen image leaves room for it again.
    file.remove_image(&mut library).unwrap();
    let (data_dir, root) = (library.data_dir(), library.root());
    assert!(file.generate_image(data_dir, &grid, root).unwrap());
    assert_eq!(files_in(&library), ["Road Trip.generated.jpg", "Road Trip.m3u"]);

    // Without any images, there is none.
    assert!(file.generate_image(data_dir, &CoverGrid::new(Vec::<&str>::new()), root).unwrap());
    assert_eq!(files_in(&library), ["Road Trip.m3u"]);

    file.generate_image(data_dir, &grid, root).unwrap();
    file.delete(&mut library).unwrap();
    assert_eq!(files_in(&library), Vec::<String>::new());
}

/// Albums `A/X` and `C/Z`, which have covers and two tracks each, and `B/Y`, which has neither,
/// in that library order.
fn library_with_covers() -> (Fixture, Library) {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X"), ("TRACKNUMBER", "1")])
        .track("A/X/2.flac", &[("ALBUMARTIST", "Alpha"), ("ALBUM", "X"), ("TRACKNUMBER", "2")])
        .write("A/X/cover.png", Fixture::png())
        .track("B/Y/1.flac", &[("ALBUMARTIST", "Beta"), ("ALBUM", "Y")])
        .track("C/Z/1.flac", &[("ALBUMARTIST", "Gamma"), ("ALBUM", "Z"), ("TRACKNUMBER", "1")])
        .track("C/Z/2.flac", &[("ALBUMARTIST", "Gamma"), ("ALBUM", "Z"), ("TRACKNUMBER", "2")])
        .write("C/Z/cover.png", Fixture::png());
    let (library, _) = fixture.scan();
    (fixture, library)
}

#[test]
fn sets_ask_for_an_image_of_the_albums_with_the_most_tracks() {
    let (_fixture, mut library) = library_with_covers();
    let set = Playlist::<Set>::create(name("Set"), &mut library).unwrap();
    let image = |library: &mut Library| library.take_image_requests().images()[0].1.iter()
        .map(|image| image.to_string())
        .collect::<Vec<_>>();

    // Z has more of its tracks, though X is first in library order.
    set.add(paths(&["A/X/1.flac", "C/Z/1.flac", "C/Z/2.flac", "B/Y/1.flac", "Z/missing.flac"]), &mut library).unwrap();
    assert_eq!(image(&mut library), ["C/Z/cover.png", "A/X/cover.png"]);
    // With as many, they keep library order.
    set.add(paths(&["A/X/2.flac"]), &mut library).unwrap();
    assert_eq!(image(&mut library), ["A/X/cover.png", "C/Z/cover.png"]);
}

#[test]
fn edits_ask_for_an_image_of_the_first_albums_with_covers() {
    let (_fixture, mut library) = library_with_covers();
    let list = Playlist::<List>::create(name("List"), &mut library).unwrap();
    let set = Playlist::<Set>::create(name("Set"), &mut library).unwrap();
    // Creating them asks for nothing, as they're empty.
    assert!(library.take_image_requests().is_empty());

    let tracks = paths(&["C/Z/1.flac", "B/Y/1.flac", "Z/missing.flac", "A/X/2.flac", "A/X/1.flac"]);
    list.add(tracks.clone(), &mut library).unwrap();
    set.add(tracks, &mut library).unwrap();
    let requests = library.take_image_requests();
    // A List's in its order, a Set's in library order.
    assert_eq!(requests.images(), [
        ("List.m3u".to_owned(), vec!["C/Z/cover.png", "A/X/cover.png"]),
        ("Set.m3u".to_owned(), vec!["A/X/cover.png", "C/Z/cover.png"]),
    ]);

    assert!(requests.make(library.root()));
    let data_dir = library.data_dir();
    assert!(list.generated_image(data_dir).is_some());
    assert!(set.generated_image(data_dir).is_some());
    // Made again from the same covers, nothing changes.
    assert!(!requests.make(library.root()));
}

#[test]
fn later_requests_replace_earlier_ones_for_the_same_playlist() {
    let (_fixture, mut library) = library_with_covers();
    let list = Playlist::<List>::create(name("List"), &mut library).unwrap();
    list.add(paths(&["A/X/1.flac"]), &mut library).unwrap();
    list.add(paths(&["C/Z/1.flac"]), &mut library).unwrap();
    list.move_entry(
        &EntryRef { index: 1, path: "C/Z/1.flac".into() },
        &EntryRef { index: 0, path: "A/X/1.flac".into() },
        &mut library,
    ).unwrap();
    assert_eq!(library.take_image_requests().images(), [
        ("List.m3u".to_owned(), vec!["C/Z/cover.png", "A/X/cover.png"]),
    ]);

    list.remove(&Removal::Album("C/Z".into()), &mut library).unwrap();
    assert_eq!(library.take_image_requests().images(), [("List.m3u".to_owned(), vec!["A/X/cover.png"])]);
}

#[test]
fn removing_a_chosen_image_asks_for_a_generated_one() {
    let (_fixture, mut library) = library_with_covers();
    let list = Playlist::<List>::new(name("List"), paths(&["A/X/1.flac"])).write(&mut library).unwrap();
    let source = library.data_dir().join("source.png");
    fs::write(&source, Fixture::png()).unwrap();
    list.set_image(library.data_dir(), &source).unwrap();
    assert!(library.take_image_requests().is_empty());

    list.remove_image(&mut library).unwrap();
    let requests = library.take_image_requests();
    assert_eq!(requests.images(), [("List.m3u".to_owned(), vec!["A/X/cover.png"])]);
    requests.make(library.root());
    assert_eq!(files_in(&library), ["List.generated.jpg", "List.m3u"]);
}

/// A playlist's tracks, in order, as a query reads them.
fn queried(name: &str, library: &mut Library) -> Vec<String> {
    let sql = format!("SELECT track_path FROM playlist_track WHERE playlist = '{name}' ORDER BY position");
    match library.run_query(&sql).unwrap() {
        Rows::Empty => Vec::new(),
        Rows::Tracks(paths) => paths.iter().map(TrackPath::to_string).collect(),
        rows => panic!("{rows:?} aren't tracks"),
    }
}

#[test]
fn queries_read_playlists_as_they_change() {
    let (_fixture, mut library) = library();
    let list = Playlist::<List>::create(name("Road: Trip"), &mut library).unwrap();
    let other = Playlist::<Set>::new(name("Other"), paths(&["B/Y/1.flac", "A/X/1.flac"])).write(&mut library).unwrap();
    assert_eq!(queried("Road: Trip", &mut library), Vec::<String>::new());

    // Missing entries are left out, without leaving gaps in the positions.
    list.add(paths(&["B/Y/1.flac", "Z/missing.flac", "A/X/2.flac", "B/Y/1.flac"]), &mut library).unwrap();
    assert_eq!(queried("Road: Trip", &mut library), ["B/Y/1.flac", "A/X/2.flac", "B/Y/1.flac"]);
    let second = "SELECT track_path FROM playlist_track WHERE playlist = 'Road: Trip' AND position = 2";
    assert_eq!(library.run_query(second).unwrap(), Rows::Tracks(paths(&["A/X/2.flac"])));

    list.move_entry(
        &EntryRef { index: 2, path: "A/X/2.flac".into() },
        &EntryRef { index: 0, path: "B/Y/1.flac".into() },
        &mut library,
    ).unwrap();
    assert_eq!(queried("Road: Trip", &mut library), ["A/X/2.flac", "B/Y/1.flac", "B/Y/1.flac"]);
    list.convert(PlaylistKind::Set, &mut library).unwrap();
    assert_eq!(queried("Road: Trip", &mut library), ["A/X/2.flac", "B/Y/1.flac"]);
    list.remove(&Removal::Album("A/X".into()), &mut library).unwrap();
    assert_eq!(queried("Road: Trip", &mut library), ["B/Y/1.flac"]);

    // Only the name changes, not the file's.
    let renamed = list.rename(name("Road? Trip"), &mut library).unwrap();
    assert_eq!(renamed, list);
    assert_eq!(queried("Road: Trip", &mut library), Vec::<String>::new());
    assert_eq!(queried("Road? Trip", &mut library), ["B/Y/1.flac"]);
    let renamed = renamed.rename(name("Road? Trip"), &mut library).unwrap();
    assert_eq!(queried("Road? Trip", &mut library), ["B/Y/1.flac"]);

    renamed.delete(&mut library).unwrap();
    assert_eq!(queried("Road? Trip", &mut library), Vec::<String>::new());
    // The other was never affected.
    assert_eq!(queried("Other", &mut library), ["A/X/1.flac", "B/Y/1.flac"]);
    other.delete(&mut library).unwrap();
    assert_eq!(library.run_query("SELECT track_path FROM playlist_track").unwrap(), Rows::Empty);
}

#[test]
fn scans_read_playlists_for_queries() {
    let (fixture, mut library) = library();
    write_by_hand(&library, "Set", "#PLAYLISTTYPE:Set\nB/Y/1.flac\nA/X/2.flac\nA/X/1.flac\n");
    write_by_hand(&library, "By Hand", "#PLAYLIST:Mix\nB/Y/1.flac\nA/X/1.flac\n");
    // One of the same name, whose file is later, is left out.
    write_by_hand(&library, "Mix", "A/X/2.flac\n");
    // One that isn't UTF-8 doesn't stop the rest.
    fs::write(PlaylistFile::dir(library.data_dir()).join("Broken.m3u"), b"\xff\xfe").unwrap();
    assert_eq!(queried("Set", &mut library), Vec::<String>::new());

    library.rescan().unwrap();
    assert_eq!(queried("Set", &mut library), ["A/X/1.flac", "A/X/2.flac", "B/Y/1.flac"]);
    assert_eq!(queried("Mix", &mut library), ["B/Y/1.flac", "A/X/1.flac"]);

    // A track that has gone leaves, and one that is back returns.
    let track = fixture.music.path().join("A/X/1.flac");
    let contents = fs::read(&track).unwrap();
    fs::remove_file(&track).unwrap();
    library.rescan().unwrap();
    assert_eq!(queried("Mix", &mut library), ["B/Y/1.flac"]);
    fs::write(&track, contents).unwrap();
    library.rescan().unwrap();
    assert_eq!(queried("Mix", &mut library), ["B/Y/1.flac", "A/X/1.flac"]);
}

#[test]
fn scans_ask_for_images_again_which_change_with_their_covers() {
    let (fixture, mut library) = library_with_covers();
    Playlist::<List>::new(name("List"), paths(&["A/X/1.flac"])).write(&mut library).unwrap();
    let chosen = Playlist::<List>::new(name("Chosen"), paths(&["A/X/1.flac"])).write(&mut library).unwrap();
    let source = fixture.data.path().join("picked.png");
    fs::write(&source, Fixture::png()).unwrap();
    chosen.set_image(library.data_dir(), &source).unwrap();

    let rescan = |library: &mut Library| {
        library.rescan().unwrap();
        library.take_image_requests()
    };
    let requests = rescan(&mut library);
    // Not for the one with a chosen image.
    assert_eq!(requests.images(), [("List.m3u".to_owned(), vec!["A/X/cover.png"])]);
    assert!(requests.make(library.root()));
    assert!(!rescan(&mut library).make(library.root()));

    image::RgbImage::new(20, 20).save(library.root().join("A/X/cover.png")).unwrap();
    assert!(rescan(&mut library).make(library.root()));
    assert!(!rescan(&mut library).make(library.root()));
}

#[test]
fn images_are_not_made_for_playlists_renamed_or_deleted_since() {
    let (_fixture, mut library) = library_with_covers();
    let list = Playlist::<List>::create(name("Old"), &mut library).unwrap();
    list.add(paths(&["A/X/1.flac"]), &mut library).unwrap();
    let requests = library.take_image_requests();
    let renamed = list.rename(name("New"), &mut library).unwrap();
    requests.make(library.root());
    assert_eq!(files_in(&library), ["New.m3u"]);

    renamed.add(paths(&["C/Z/1.flac"]), &mut library).unwrap();
    let requests = library.take_image_requests();
    renamed.delete(&mut library).unwrap();
    requests.make(library.root());
    assert_eq!(files_in(&library), Vec::<String>::new());
}

#[test]
fn tracks_are_appended_to_lists_and_merged_into_sets() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac"]);
    let list = Playlist::<List>::new(name("List"), entries.clone()).write(&mut library).unwrap();
    let set = Playlist::<Set>::new(name("Set"), entries).write(&mut library).unwrap();
    let added = paths(&["A/X/2.flac", "B/Y/1.flac", "A/X/1.flac"]);

    let result = list.add(added.clone(), &mut library).unwrap();
    assert_eq!(result, Added { name: name("List"), count: 3 });
    assert_eq!(read(&list, &mut library).2, [
        "B/Y/1.flac", "Z/missing.flac", "A/X/2.flac", "B/Y/1.flac", "A/X/1.flac",
    ]);

    // B/Y/1 was already in it.
    assert_eq!(set.add(added, &mut library).unwrap().count, 2);
    assert_eq!(read(&set, &mut library).2, ["A/X/1.flac", "A/X/2.flac", "B/Y/1.flac", "Z/missing.flac"]);
}

#[test]
fn adding_keeps_a_file_whose_name_differs_from_its_playlist() {
    let (_fixture, mut library) = library();
    let file = write_by_hand(&library, "by hand", "#PLAYLIST:Road Trip\nA/X/1.flac\n");
    file.add(paths(&["B/Y/1.flac"]), &mut library).unwrap();
    assert_eq!(files_in(&library), ["by hand.m3u"]);
    assert_eq!(read(&file, &mut library).2, ["A/X/1.flac", "B/Y/1.flac"]);
}

fn entry(index: usize, path: &str) -> EntryRef {
    EntryRef { index, path: path.into() }
}

#[test]
fn list_entries_take_the_place_of_others_keeping_missing_ones() {
    let (_fixture, mut library) = library();
    let entries = paths(&["A/X/1.flac", "Z/missing.flac", "A/X/2.flac", "B/Y/1.flac"]);
    let list = Playlist::<List>::new(name("List"), entries).write(&mut library).unwrap();

    list.move_entry(&entry(3, "B/Y/1.flac"), &entry(0, "A/X/1.flac"), &mut library).unwrap();
    assert_eq!(read(&list, &mut library).2, ["B/Y/1.flac", "A/X/1.flac", "Z/missing.flac", "A/X/2.flac"]);
    list.move_entry(&entry(0, "B/Y/1.flac"), &entry(3, "A/X/2.flac"), &mut library).unwrap();
    assert_eq!(read(&list, &mut library).2, ["A/X/1.flac", "Z/missing.flac", "A/X/2.flac", "B/Y/1.flac"]);
}

#[test]
fn tracks_are_inserted_into_lists_before_an_entry_and_merged_into_sets() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac"]);
    let list = Playlist::<List>::new(name("List"), entries.clone()).write(&mut library).unwrap();
    let set = Playlist::<Set>::new(name("Set"), entries).write(&mut library).unwrap();
    let added = paths(&["A/X/2.flac", "B/Y/1.flac"]);

    let result = list.insert(added.clone(), &entry(1, "Z/missing.flac"), &mut library).unwrap();
    assert_eq!(result, Added { name: name("List"), count: 2 });
    assert_eq!(read(&list, &mut library).2, ["B/Y/1.flac", "A/X/2.flac", "B/Y/1.flac", "Z/missing.flac"]);
    let stale = list.insert(added.clone(), &entry(1, "Z/missing.flac"), &mut library);
    assert!(matches!(stale, Err(PlaylistError::Changed)));

    // The entry doesn't matter to a Set, and B/Y/1 was already in it.
    assert_eq!(set.insert(added, &entry(0, "B/Y/1.flac"), &mut library).unwrap().count, 1);
    assert_eq!(read(&set, &mut library).2, ["A/X/2.flac", "B/Y/1.flac", "Z/missing.flac"]);
}

#[test]
fn stale_entries_and_reordering_sets_are_refused() {
    let (_fixture, mut library) = library();
    let entries = paths(&["A/X/1.flac", "A/X/2.flac"]);
    let list = Playlist::<List>::new(name("List"), entries.clone()).write(&mut library).unwrap();
    let set = Playlist::<Set>::new(name("Set"), entries).write(&mut library).unwrap();

    let moved = list.move_entry(&entry(0, "A/X/2.flac"), &entry(1, "A/X/2.flac"), &mut library);
    assert!(matches!(moved, Err(PlaylistError::Changed)));
    let removed = list.remove(&Removal::Entry(entry(5, "A/X/1.flac")), &mut library);
    assert!(matches!(removed, Err(PlaylistError::Changed)));
    let moved = set.move_entry(&entry(0, "A/X/1.flac"), &entry(1, "A/X/2.flac"), &mut library);
    assert!(matches!(moved, Err(PlaylistError::Unordered)));
    assert_eq!(read(&list, &mut library).2, ["A/X/1.flac", "A/X/2.flac"]);
}

#[test]
fn entries_are_removed_alone_or_by_album_artist_or_missing() {
    let (_fixture, mut library) = library();
    let entries = paths(&["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac", "B/Y/1.flac", "A/X/2.flac"]);
    let list = Playlist::<List>::new(name("List"), entries).write(&mut library).unwrap();

    // Only that one of the repeats.
    assert_eq!(list.remove(&Removal::Entry(entry(3, "B/Y/1.flac")), &mut library).unwrap(), 1);
    assert_eq!(read(&list, &mut library).2, ["B/Y/1.flac", "Z/missing.flac", "A/X/1.flac", "A/X/2.flac"]);
    assert_eq!(list.remove(&Removal::Album("A/X".into()), &mut library).unwrap(), 2);
    assert_eq!(read(&list, &mut library).2, ["B/Y/1.flac", "Z/missing.flac"]);
    assert_eq!(list.remove(&Removal::Missing, &mut library).unwrap(), 1);
    assert_eq!(read(&list, &mut library).2, ["B/Y/1.flac"]);
    assert_eq!(list.remove(&Removal::Artist("B".into()), &mut library).unwrap(), 1);
    assert_eq!(read(&list, &mut library).2, Vec::<String>::new());
}

#[test]
fn a_missing_file_is_an_error() {
    let (_fixture, mut library) = library();
    let file = PlaylistFile::from_stem("Nothing").unwrap();
    assert!(file.read(&mut library).is_err());
    let item = Enqueue::List { file, name: name("Nothing") };
    assert!(Entry::resolve(item, &mut library).is_err());
}
