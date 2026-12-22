use std::sync::Arc;

use super::{Enqueue, Entry, EntryId, Play, Queue, Slot};
use crate::{fixture::Fixture, library::Library};

/// Artist A, with albums X (tracks 1, 2 and 3, but 3 is not in the default tracklist) and Y
/// (track 1, without a tracklist).
fn library() -> (Fixture, Library) {
    let fixture = Fixture::new();
    fixture.track("A/X/1.flac", &[("DATE", "2000"), ("TRACKNUMBER", "1")])
        .track("A/X/2.flac", &[("DATE", "2000"), ("TRACKNUMBER", "2")])
        .track("A/X/3.flac", &[("DATE", "2000"), ("TRACKNUMBER", "3")])
        .write("A/X/X.m3u", "2.flac\n1.flac\n")
        .write("A/X/All.m3u", "1.flac\n2.flac\n3.flac\n")
        .track("A/Y/1.flac", &[("DATE", "1990")]);
    let (library, _) = fixture.scan();
    (fixture, library)
}

fn names(tracks: &[Arc<Play>]) -> Vec<&str> {
    tracks.iter().map(|track| track.path().as_str()).collect()
}

fn current(queue: &Queue) -> Option<&str> {
    queue.current_track().map(|track| track.path().as_str())
}

/// A queue of the tracklist X/All (1, 2, 3) then the album Y (1).
fn queue() -> (Queue, [EntryId; 2]) {
    let (_fixture, mut library) = library();
    let mut queue = Queue::default();
    for item in [Enqueue::Tracklist("A/X/All.m3u".into()), Enqueue::Album("A/Y".into())] {
        queue.push(Entry::resolve(item, &mut library).unwrap().0.unwrap());
    }
    let ids = [queue.entries()[0].id(), queue.entries()[1].id()];
    (queue, ids)
}

fn extra() -> Entry {
    let (_fixture, mut library) = library();
    Entry::resolve(Enqueue::Track("A/X/2.flac".into()), &mut library).unwrap().0.unwrap()
}

#[test]
fn items_yield_tracks() {
    let (_fixture, mut library) = library();
    let mut resolve = |item: Enqueue| item.resolve(&mut library).unwrap().tracks;
    assert_eq!(names(&resolve(Enqueue::Track("A/X/3.flac".into()))), ["A/X/3.flac"]);
    assert_eq!(names(&resolve(Enqueue::Album("A/X".into()))), ["A/X/2.flac", "A/X/1.flac"]);
    assert_eq!(names(&resolve(Enqueue::Album("A/Y".into()))), ["A/Y/1.flac"]);
    assert_eq!(resolve(Enqueue::Tracklist("A/X/All.m3u".into())).len(), 3);
    assert_eq!(
        names(&resolve(Enqueue::Artist("A".into()))),
        ["A/Y/1.flac", "A/X/2.flac", "A/X/1.flac"],
    );
}

#[test]
fn tracks_share_the_details_of_their_album_and_artist() {
    let (_fixture, mut library) = library();
    let tracks = Enqueue::Artist("A".into()).resolve(&mut library).unwrap().tracks;
    let albums: Vec<_> = tracks.iter().map(|play| play.album().dir().as_str()).collect();
    assert_eq!(albums, ["A/Y", "A/X", "A/X"]);
    assert!(std::ptr::eq(tracks[1].album(), tracks[2].album()));
    assert!(std::ptr::eq(tracks[0].artist(), tracks[2].artist()));
    assert_eq!(tracks[0].artist().name().as_str(), "Artist");
}

#[test]
fn items_without_tracks_make_no_entry() {
    let (_fixture, mut library) = library();
    for item in [Enqueue::Track("A/X/missing.flac".into()), Enqueue::Artist("B".into()).shuffled()] {
        assert!(Entry::resolve(item, &mut library).unwrap().0.is_none());
    }
}

#[test]
fn shuffled_keeps_every_track_in_a_fixed_order() {
    let (_fixture, mut library) = library();
    let item = Enqueue::Tracklist("A/X/All.m3u".into()).shuffled();
    let entry = Entry::resolve(item, &mut library).unwrap().0.unwrap();
    let mut sorted = names(entry.tracks());
    sorted.sort();
    assert_eq!(sorted, ["A/X/1.flac", "A/X/2.flac", "A/X/3.flac"]);

    let mut queue = Queue::default();
    let (id, order) = (entry.id(), names(entry.tracks()).join(" "));
    queue.push(entry);
    queue.decompose(id);
    let decomposed: Vec<_> = queue.entries().iter().map(|e| e.current().path().as_str()).collect();
    assert_eq!(decomposed.join(" "), order);
}

#[test]
fn steps_through_and_back() {
    let (mut queue, _) = queue();
    let forward = ["A/X/1.flac", "A/X/2.flac", "A/X/3.flac", "A/Y/1.flac"];
    for (index, path) in forward.into_iter().enumerate() {
        assert_eq!(current(&queue), Some(path));
        assert_eq!(queue.peek().map(|t| t.path().as_str()), forward.get(index + 1).copied());
        queue.advance();
    }
    assert_eq!(current(&queue), None);
    queue.advance();
    assert_eq!(current(&queue), None);
    for path in forward.into_iter().rev() {
        queue.back();
        assert_eq!(current(&queue), Some(path));
    }
    queue.back();
    assert_eq!(current(&queue), Some("A/X/1.flac"));
    assert_eq!(queue.entries().len(), 2);
}

#[test]
fn entries_start_again_when_reached_again() {
    let (mut queue, _) = queue();
    queue.select(Slot { entry: 0, track: 2 });
    queue.select(Slot { entry: 1, track: 0 });
    queue.back();
    assert_eq!(current(&queue), Some("A/X/3.flac"));
    let x = queue.entries()[0].id();
    queue.move_to(x, 1);
    queue.select(Slot { entry: 0, track: 0 });
    queue.advance();
    assert_eq!(current(&queue), Some("A/X/1.flac"));
}

/// An entry for each track, as an open List has.
fn track_entries(paths: &[&str]) -> Vec<Entry> {
    let (_fixture, mut library) = library();
    paths.iter()
        .map(|path| Entry::resolve(Enqueue::Track((*path).into()), &mut library).unwrap().0.unwrap())
        .collect()
}

#[test]
fn replacing_keeps_the_current_track_nearest_where_it_was() {
    let (mut queue, _) = queue();
    queue.select(Slot { entry: 0, track: 1 });
    // A/X/2 was second. Of its two places, the first is nearer.
    let kept = queue.replace(track_entries(&["A/X/2.flac", "A/Y/1.flac", "A/X/1.flac", "A/X/2.flac"]));
    assert!(kept);
    assert_eq!(queue.current_slot(), Some(Slot { entry: 0, track: 0 }));

    queue.select(Slot { entry: 2, track: 0 });
    assert!(queue.replace(track_entries(&["A/Y/1.flac", "A/X/2.flac", "A/X/2.flac", "A/X/1.flac"])));
    assert_eq!(current(&queue), Some("A/X/1.flac"));
    assert_eq!(queue.current_slot(), Some(Slot { entry: 3, track: 0 }));
}

#[test]
fn replacing_without_the_current_track_moves_to_what_took_its_place() {
    let (mut queue, _) = queue();
    queue.select(Slot { entry: 0, track: 1 });
    assert!(!queue.replace(track_entries(&["A/X/1.flac", "A/X/3.flac", "A/Y/1.flac"])));
    assert_eq!(current(&queue), Some("A/X/3.flac"));

    // Past the last track, the queue is at its end.
    assert!(!queue.replace(track_entries(&["A/X/1.flac"])));
    assert_eq!(current(&queue), None);
    assert!(!queue.replace(track_entries(&["A/X/1.flac"])));
    assert_eq!(current(&queue), None);
}

#[test]
fn selecting_a_missing_slot_does_nothing() {
    let (mut queue, _) = queue();
    for slot in [Slot { entry: 0, track: 3 }, Slot { entry: 2, track: 0 }] {
        queue.select(slot);
        assert_eq!(queue.current_slot(), Some(Slot { entry: 0, track: 0 }));
    }
}

#[test]
fn inserting_keeps_the_current_track() {
    for index in 0..=2 {
        let (mut queue, _) = queue();
        queue.select(Slot { entry: 1, track: 0 });
        queue.insert(index, extra());
        assert_eq!(current(&queue), Some("A/Y/1.flac"), "inserted at {index}");
        assert_eq!(queue.entries().len(), 3);
    }
}

#[test]
fn entries_added_while_nothing_is_current_become_current() {
    for (index, expected) in [(0, 0), (1, 1), (2, 2)] {
        let (mut queue, _) = queue();
        queue.select_end();
        queue.insert(index, extra());
        assert_eq!(current(&queue), Some("A/X/2.flac"), "inserted at {index}");
        assert_eq!(queue.current_index(), Some(expected));
        // Once something is current, adding doesn't change it.
        queue.push(extra());
        assert_eq!(queue.current_index(), Some(expected));
    }
}

#[test]
fn replacing_while_nothing_is_current_makes_the_first_track_added_current() {
    let (mut queue, _) = queue();
    queue.select_end();
    // Removing makes nothing current.
    assert!(!queue.replace(track_entries(&["A/X/1.flac", "A/X/3.flac"])));
    assert_eq!(current(&queue), None);
    // Neither does reordering, or adding nothing.
    assert!(!queue.replace(track_entries(&["A/X/3.flac", "A/X/1.flac"])));
    assert_eq!(current(&queue), None);

    // A repeat inserted in the middle.
    assert!(!queue.replace(track_entries(&["A/X/3.flac", "A/X/3.flac", "A/Y/1.flac", "A/X/1.flac"])));
    assert_eq!(queue.current_slot(), Some(Slot { entry: 1, track: 0 }));

    // Appended to an empty queue.
    let mut queue = Queue::default();
    assert!(!queue.replace(track_entries(&["A/Y/1.flac", "A/X/1.flac"])));
    assert_eq!(current(&queue), Some("A/Y/1.flac"));
}

#[test]
fn removing_moves_on_only_from_the_current_entry() {
    let (mut first, [x, y]) = queue();
    first.advance();
    assert!(first.remove(x));
    assert_eq!(current(&first), Some("A/Y/1.flac"));
    assert!(first.remove(y));
    assert_eq!(current(&first), None);
    assert!(!first.remove(y));

    let (mut second, [x, y]) = queue();
    second.advance();
    assert!(!second.remove(y));
    assert_eq!(current(&second), Some("A/X/2.flac"));

    let (mut third, [x2, _]) = queue();
    third.select(Slot { entry: 1, track: 0 });
    assert!(!third.remove(x2));
    assert_eq!(current(&third), Some("A/Y/1.flac"));
    assert!(!second.remove(x2));
    assert!(second.remove(x));
}

#[test]
fn moving_keeps_the_current_track() {
    let (mut queue, [x, y]) = queue();
    queue.advance();
    queue.move_to(x, 1);
    assert_eq!(current(&queue), Some("A/X/2.flac"));
    assert_eq!(queue.current_index(), Some(1));
    queue.move_to(y, 10);
    assert_eq!(queue.current_index(), Some(0));
    assert_eq!(current(&queue), Some("A/X/2.flac"));
}

#[test]
fn decomposing_keeps_the_current_track() {
    let (mut queue, [x, y]) = queue();
    queue.advance();
    queue.decompose(x);
    assert_eq!(current(&queue), Some("A/X/2.flac"));
    assert_eq!((queue.entries().len(), queue.current_index()), (4, Some(1)));
    queue.decompose(y);
    assert_eq!(queue.entries().len(), 4);

    let (mut later, [x, _]) = self::queue();
    later.select(Slot { entry: 1, track: 0 });
    later.decompose(x);
    assert_eq!(current(&later), Some("A/Y/1.flac"));
    later.back();
    assert_eq!(current(&later), Some("A/X/3.flac"));
}

#[test]
fn removing_a_track_keeps_the_rest_as_the_same_entry() {
    let (mut queue, [x, _]) = queue();
    queue.advance();
    // Before the current track, which stays current.
    assert!(!queue.remove_track(x, 0, &"A/X/1.flac".into()));
    let entry = &queue.entries()[0];
    assert_eq!((entry.id(), names(entry.tracks())), (x, vec!["A/X/2.flac", "A/X/3.flac"]));
    assert_eq!(*entry.item(), Enqueue::Tracklist("A/X/All.m3u".into()));
    assert_eq!(current(&queue), Some("A/X/2.flac"));
    // After it.
    assert!(!queue.remove_track(x, 1, &"A/X/3.flac".into()));
    assert_eq!(names(queue.entries()[0].tracks()), ["A/X/2.flac"]);
    assert_eq!(current(&queue), Some("A/X/2.flac"));
}

#[test]
fn removing_the_current_track_moves_on_to_the_next() {
    let (mut queue, [x, y]) = queue();
    // Within the entry.
    assert!(queue.remove_track(x, 0, &"A/X/1.flac".into()));
    assert_eq!(current(&queue), Some("A/X/2.flac"));
    // From its last track, to the next entry's first.
    queue.advance();
    assert!(queue.remove_track(x, 1, &"A/X/3.flac".into()));
    assert_eq!(current(&queue), Some("A/Y/1.flac"));
    assert_eq!(queue.entries()[0].cursor(), 0);
    // An entry's only track removes the entry, and the last moves to the end.
    assert!(queue.remove_track(y, 0, &"A/Y/1.flac".into()));
    assert_eq!(queue.entries().len(), 1);
    assert_eq!(current(&queue), None);
}

#[test]
fn a_track_that_has_changed_since_is_left() {
    let (mut queue, [x, _]) = queue();
    assert!(!queue.remove_track(x, 0, &"A/X/2.flac".into()));
    assert!(!queue.remove_track(x, 3, &"A/X/1.flac".into()));
    assert!(!queue.remove_track(extra().id(), 0, &"A/X/2.flac".into()));
    assert_eq!(names(queue.entries()[0].tracks()), ["A/X/1.flac", "A/X/2.flac", "A/X/3.flac"]);
}

#[test]
fn clearing_leaves_the_queue_at_its_end() {
    let (mut queue, _) = queue();
    queue.clear();
    assert_eq!(current(&queue), None);
    queue.back();
    queue.push(extra());
    assert_eq!(current(&queue), Some("A/X/2.flac"));
}
