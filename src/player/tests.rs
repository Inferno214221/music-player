use std::{cell::RefCell, collections::VecDeque, fs, rc::Rc, sync::{Arc, Mutex}, time::Duration};

use super::{Command, Config, Notice, OpenLibrary, core::Core};
use crate::{app_data::Settings, audio::{Audio, AudioEvent, Output, OutputError, SourceId, Volume}, fixture::Fixture, history::History, library::Library, queue::{Enqueue, Entry, EntryId}, state::State};

/// Audio in the fake output, named by its file's title tag.
#[derive(Debug, Clone)]
struct FakeSource {
    id: SourceId,
    name: String,
}

#[derive(Default)]
struct FakeState {
    next_id: u64,
    playing: Option<FakeSource>,
    next: Option<FakeSource>,
    paused: bool,
    volume: Volume,
    position: Duration,
    /// Sent to the core when the test says so.
    events: VecDeque<AudioEvent>,
    /// How many times the device was reopened.
    reopened: usize,
    /// How many times the device was released.
    released: usize,
    /// Whether reopening fails, as though there were no device.
    no_device: bool,
    /// Whether starting a track fails, as though it couldn't be decoded.
    undecodable: bool,
}

/// An output in which time only passes when a test says so.
#[derive(Clone, Default)]
struct FakeOutput(Rc<RefCell<FakeState>>);

impl FakeOutput {
    fn source(&self, audio: &Audio) -> Result<FakeSource, OutputError> {
        let text = String::from_utf8_lossy(audio.bytes());
        let (_, rest) = text.split_once("TITLE=")
            .ok_or_else(|| OutputError::Decode("not audio".to_owned()))?;
        let mut state = self.0.borrow_mut();
        state.next_id += 1;
        Ok(FakeSource { id: SourceId(state.next_id), name: rest[..2].to_owned() })
    }

    fn finish(&self) {
        let mut state = self.0.borrow_mut();
        let ended = state.playing.take().unwrap();
        state.events.push_back(AudioEvent::Ended(ended.id));
        state.position = Duration::ZERO;
        if let Some(next) = state.next.take() {
            state.events.push_back(AudioEvent::Started(next.id));
            state.playing = Some(next);
        }
    }

    fn playing(&self) -> Option<String> {
        self.0.borrow().playing.as_ref().map(|source| source.name.clone())
    }

    fn next(&self) -> Option<String> {
        self.0.borrow().next.as_ref().map(|source| source.name.clone())
    }
}

impl Output for FakeOutput {
    fn start(
        &mut self,
        audio: &Audio,
        position: Duration,
        paused: bool,
    ) -> Result<SourceId, OutputError> {
        if self.0.borrow().undecodable {
            return Err(OutputError::Decode("undecodable".to_owned()));
        }
        let source = self.source(audio)?;
        let mut state = self.0.borrow_mut();
        let id = source.id;
        (state.position, state.paused, state.next) = (position, paused, None);
        state.playing = Some(source);
        state.events.push_back(AudioEvent::Started(id));
        Ok(id)
    }

    fn set_next(&mut self, audio: &Audio) -> Result<SourceId, OutputError> {
        let source = self.source(audio)?;
        let mut state = self.0.borrow_mut();
        assert!(state.next.is_none(), "there was already a next");
        let id = source.id;
        if state.playing.is_some() {
            state.next = Some(source);
        } else {
            // The queue was silent, so it starts straight away.
            state.playing = Some(source);
            state.events.push_back(AudioEvent::Started(id));
        }
        Ok(id)
    }

    fn take_next(&mut self) -> bool {
        self.0.borrow_mut().next.take().is_some()
    }

    fn set_paused(&mut self, paused: bool) {
        self.0.borrow_mut().paused = paused;
    }

    fn set_volume(&mut self, volume: Volume) {
        self.0.borrow_mut().volume = volume;
    }

    fn stop(&mut self) {
        let mut state = self.0.borrow_mut();
        (state.playing, state.next) = (None, None);
    }

    fn release(&mut self) {
        self.stop();
        let mut state = self.0.borrow_mut();
        state.position = Duration::ZERO;
        state.released += 1;
    }

    fn reopen(&mut self) -> Result<(), OutputError> {
        self.stop();
        let mut state = self.0.borrow_mut();
        state.position = Duration::ZERO;
        if state.no_device {
            return Err(OutputError::Device("no device".to_owned()));
        }
        state.reopened += 1;
        Ok(())
    }

    fn position(&self) -> Duration {
        self.0.borrow().position
    }
}

/// What the core needs to open `library`, with its saved queue.
fn open_library(library: &mut Library) -> OpenLibrary {
    let mut state = State::open(library.data_dir()).unwrap();
    let saved = state.load(library).unwrap();
    let history = History::open(library.data_dir()).unwrap();
    OpenLibrary { root: library.root().into(), history, state, saved }
}

/// A core over artist A, with albums X (X1, X2 and X3) and Y (Y1 and Y2). Each track is 2 seconds.
struct Player {
    files: Fixture,
    library: Library,
    output: FakeOutput,
    core: Core<FakeOutput>,
    notices: Arc<Mutex<Vec<Notice>>>,
}

impl Player {
    fn new() -> Self {
        let files = Fixture::new();
        for (album, name) in [("X", "X1"), ("X", "X2"), ("X", "X3"), ("Y", "Y1"), ("Y", "Y2")] {
            files.track(&format!("A/{album}/{name}.flac"), &[
                ("TITLE", name), ("TRACKNUMBER", &name[1..]),
            ]);
        }
        Self::open(files, Self::config())
    }

    fn config() -> Config {
        Config {
            history_threshold: Duration::from_secs(1),
            release_when_paused: false,
            ..Config::default()
        }
    }

    fn open(files: Fixture, config: Config) -> Self {
        let (mut library, _) = files.scan();
        let settings = Settings::open(&files.app_dir()).unwrap();
        let output = FakeOutput::default();
        let notices = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::clone(&notices);
        let mut core = Core::new(config, output.clone(), settings, move |notice| {
            sent.lock().unwrap().push(notice);
        });
        core.command(Command::OpenLibrary(Box::new(open_library(&mut library))));
        Player { files, library, output, core, notices }
    }

    /// Closes the app, then opens it again.
    fn restart(self) -> Self {
        self.restart_with(Self::config())
    }

    fn restart_with(mut self, config: Config) -> Self {
        self.core.save_progress();
        let Player { files, library, core, .. } = self;
        drop((library, core));
        Self::open(files, config)
    }

    /// With the albums X and Y queued, and playing.
    fn playing() -> Self {
        let mut player = Player::new();
        player.enqueue("X", None);
        player.enqueue("Y", None);
        player.send(Command::Play);
        player
    }

    fn entry(&mut self, album: &str) -> Entry {
        let item = Enqueue::Album(format!("A/{album}").as_str().into());
        Entry::resolve(item, &mut self.library).unwrap().0.unwrap()
    }

    /// An entry for each track, by name, as an open List has.
    fn track_entries(&mut self, names: &[&str]) -> Vec<Entry> {
        names.iter()
            .map(|name| {
                let item = Enqueue::Track(format!("A/{}/{name}.flac", &name[..1]).as_str().into());
                Entry::resolve(item, &mut self.library).unwrap().0.unwrap()
            })
            .collect()
    }

    /// Adds an album before the entry at an index, or to the end.
    fn enqueue(&mut self, album: &str, index: Option<usize>) {
        let entry = self.entry(album);
        let next = index.map(|index| self.id(index));
        self.send(Command::Enqueue(entry, next));
    }

    fn send(&mut self, command: Command) {
        self.core.command(command);
    }

    /// Delivers the output's events to the core.
    fn deliver(&mut self) {
        loop {
            let event = self.output.0.borrow_mut().events.pop_front();
            match event {
                Some(event) => self.core.audio(event),
                None => return,
            }
        }
    }

    /// The current track ends.
    fn finish(&mut self) {
        self.output.finish();
        self.deliver();
    }

    fn play_to(&mut self, millis: u64) {
        self.output.0.borrow_mut().position = Duration::from_millis(millis);
        self.core.tick();
    }

    fn id(&self, index: usize) -> EntryId {
        self.core.state().queue.entries()[index].id()
    }

    fn current(&self) -> Option<String> {
        self.core.state().current_track().map(|track| track.title().to_string())
    }

    /// Checks the current track, that it is the one playing, and the one set to follow it.
    #[track_caller]
    fn assert_playing(&self, current: &str, next: Option<&str>) {
        assert_eq!(self.current().as_deref(), Some(current));
        assert_eq!(self.output.playing().as_deref(), Some(current));
        assert_eq!(self.output.next().as_deref(), next);
        assert!(!self.core.state().paused);
    }

    /// Checks that nothing is playing at the end of the queue.
    #[track_caller]
    fn assert_ended(&self) {
        assert_eq!((self.current(), self.output.playing()), (None, None));
        assert!(self.core.state().paused);
    }

    fn history(&mut self) -> Vec<String> {
        let mut history = History::open(self.library.data_dir()).unwrap();
        let page = history.before(None, 100, &mut self.library).unwrap();
        page.played.iter().rev().map(|played| played.track.title().to_string()).collect()
    }

    fn delete(&self, path: &str) {
        fs::remove_file(self.files.music.path().join(path)).unwrap();
    }

    fn skipped(&self) -> Vec<String> {
        std::mem::take(&mut *self.notices.lock().unwrap())
            .into_iter()
            .map(|notice| match notice {
                Notice::Skipped { track, .. } => track.to_string(),
                other => panic!("{other}"),
            })
            .collect()
    }
}

#[test]
fn queueing_does_not_play() {
    let mut player = Player::new();
    player.send(Command::Play);
    player.assert_ended();
    player.enqueue("X", None);
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert_eq!(player.output.playing(), None);
    player.send(Command::Play);
    player.assert_playing("X1", Some("X2"));
}

#[test]
fn plays_through_entries_to_the_end() {
    let mut player = Player::playing();
    for (current, next) in [
        ("X1", Some("X2")), ("X2", Some("X3")), ("X3", Some("Y1")), ("Y1", Some("Y2")), ("Y2", None),
    ] {
        player.assert_playing(current, next);
        player.finish();
    }
    player.assert_ended();
    assert_eq!(player.core.state().queue.entries().len(), 2);
    player.send(Command::Previous);
    assert_eq!(player.current().as_deref(), Some("Y2"));
    assert_eq!(player.output.playing(), None);
}

#[test]
fn added_after_the_end_becomes_current_without_playing() {
    let mut player = Player::playing();
    for _ in 0..5 {
        player.finish();
    }
    player.enqueue("X", None);
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert!(player.core.state().paused);
    assert_eq!(player.output.playing(), None);
}

#[test]
fn inserted_while_nothing_is_current_becomes_current_without_playing() {
    let mut player = Player::playing();
    for _ in 0..5 {
        player.finish();
    }
    player.enqueue("Y", Some(0));
    assert_eq!(player.current().as_deref(), Some("Y1"));
    assert_eq!(player.core.state().queue.current_index(), Some(0));
    assert!(player.core.state().paused);
    assert_eq!(player.output.playing(), None);
    player.send(Command::Play);
    player.assert_playing("Y1", Some("Y2"));
}

#[test]
fn replacing_while_nothing_is_current_makes_the_first_track_added_current() {
    let mut player = Player::new();
    player.send(Command::SetAside(Vec::new()));
    player.assert_ended();
    let entries = player.track_entries(&["Y1", "X1"]);
    player.send(Command::Replace(entries));
    assert_eq!(player.current().as_deref(), Some("Y1"));
    assert!(player.core.state().paused);
    assert_eq!(player.output.playing(), None);
}

#[test]
fn next_and_previous() {
    let mut player = Player::playing();
    player.send(Command::Previous);
    player.assert_playing("X1", Some("X2"));
    player.send(Command::Next);
    player.send(Command::Next);
    player.send(Command::Next);
    player.assert_playing("Y1", Some("Y2"));
    player.send(Command::Previous);
    player.assert_playing("X3", Some("Y1"));
}

#[test]
fn changing_track_while_paused_stays_paused() {
    let mut player = Player::playing();
    player.send(Command::Pause);
    player.send(Command::Next);
    assert_eq!(player.current().as_deref(), Some("X2"));
    assert_eq!(player.output.playing(), None);
    player.send(Command::PlayPause);
    player.assert_playing("X2", Some("X3"));
}

#[test]
fn pausing_keeps_what_is_next() {
    let mut player = Player::playing();
    player.send(Command::Pause);
    assert!(player.output.0.borrow().paused);
    assert_eq!(player.output.next().as_deref(), Some("X2"));
    player.send(Command::Play);
    player.assert_playing("X1", Some("X2"));
}

#[test]
fn volume_changes_without_affecting_what_is_next() {
    let mut player = Player::playing();
    assert_eq!(player.output.0.borrow().volume, Volume::FULL);
    let volume = Volume::new(0.5);
    player.send(Command::SetVolume(volume));
    assert_eq!(player.output.0.borrow().volume, volume);
    assert_eq!(player.core.state().volume, volume);
    player.assert_playing("X1", Some("X2"));
}

#[test]
fn volume_is_restored_unless_overridden() {
    let mut player = Player::new();
    let volume = Volume::new(0.5);
    player.send(Command::SetVolume(volume));
    let player = player.restart();
    assert_eq!(player.output.0.borrow().volume, volume);
    assert_eq!(player.core.state().volume, volume);

    let overridden = Volume::new(0.25);
    let config = Config { volume: Some(overridden), ..Player::config() };
    let player = player.restart_with(config);
    assert_eq!(player.output.0.borrow().volume, overridden);
    // The override is saved like any other change.
    let player = player.restart();
    assert_eq!(player.core.state().volume, overridden);
}

#[test]
fn an_unreadable_volume_starts_full() {
    for value in ["loud", "NaN"] {
        let files = Fixture::new();
        files.track("A/X/X1.flac", &[("TITLE", "X1")]);
        Settings::open(&files.app_dir()).unwrap().set("volume", value).unwrap();
        let player = Player::open(files, Player::config());
        assert_eq!(player.core.state().volume, Volume::FULL);
    }
}

#[test]
fn seeks_within_the_track() {
    let mut player = Player::playing();
    player.send(Command::Seek(Duration::from_millis(500)));
    player.assert_playing("X1", Some("X2"));
    assert_eq!(player.core.position(), Duration::from_millis(500));
    player.send(Command::Seek(Duration::from_secs(60)));
    assert_eq!(player.core.position(), Duration::from_secs(2));
    player.deliver();
    player.finish();
    player.assert_playing("X2", Some("X3"));
    assert_eq!(player.core.position(), Duration::ZERO);
}

#[test]
fn a_failed_seek_keeps_the_position_and_counts_as_a_seek() {
    let mut player = Player::playing();
    player.play_to(500);
    let seeks = player.core.state().seeks;
    player.output.0.borrow_mut().undecodable = true;
    player.send(Command::Seek(Duration::from_millis(1500)));
    assert_eq!(player.core.position(), Duration::from_millis(500));
    assert_eq!(player.core.state().seeks, seeks + 1);
    assert!(matches!(player.notices.lock().unwrap().as_slice(), [Notice::Seek { .. }]));
}

#[test]
fn stop_pauses_at_the_start() {
    let mut player = Player::playing();
    player.play_to(700);
    player.send(Command::Stop);
    assert!(player.core.state().paused && player.output.0.borrow().paused);
    assert_eq!(player.core.position(), Duration::ZERO);
}

#[test]
fn selects_tracks() {
    let mut player = Player::playing();
    player.send(Command::Select(player.id(1), 1));
    player.assert_playing("Y2", None);
    player.send(Command::Select(player.id(0), 5));
    player.assert_playing("Y2", None);
}

#[test]
fn edits_change_what_is_next_but_not_what_is_playing() {
    let mut player = Player::playing();
    player.finish();
    player.finish();
    player.assert_playing("X3", Some("Y1"));
    player.send(Command::Remove(player.id(1)));
    player.assert_playing("X3", None);
    player.enqueue("X", None);
    player.assert_playing("X3", Some("X1"));
    player.enqueue("Y", Some(1));
    player.assert_playing("X3", Some("Y1"));
    player.send(Command::Move(player.id(0), 2));
    player.assert_playing("X3", None);
    player.send(Command::Move(player.id(2), 0));
    player.send(Command::Decompose(player.id(0)));
    player.assert_playing("X3", Some("Y1"));
    player.send(Command::Move(player.id(2), 0));
    player.assert_playing("X3", Some("X1"));
}

#[test]
fn adding_before_a_removed_entry_adds_to_the_end() {
    let mut player = Player::playing();
    let removed = player.id(1);
    player.send(Command::Remove(removed));
    let entry = player.entry("Y");
    player.send(Command::Enqueue(entry, Some(removed)));
    player.assert_playing("X1", Some("X2"));
    player.enqueue("X", Some(0));
    let titles: Vec<String> = player.core.state().queue.entries().iter()
        .map(|entry| entry.tracks()[0].title().to_string())
        .collect();
    assert_eq!(titles, ["X1", "X1", "Y1"]);
}

#[test]
fn removing_a_track_changes_what_is_next_or_moves_on() {
    let mut player = Player::playing();
    // The next track, which the one after takes the place of.
    player.send(Command::RemoveTrack(player.id(0), 1, "A/X/X2.flac".into()));
    player.assert_playing("X1", Some("X3"));
    // The current one, which moves on to the next, still playing.
    player.send(Command::RemoveTrack(player.id(0), 0, "A/X/X1.flac".into()));
    player.assert_playing("X3", Some("Y1"));
    // From the entry's last, to the next entry.
    player.send(Command::RemoveTrack(player.id(0), 0, "A/X/X3.flac".into()));
    player.assert_playing("Y1", Some("Y2"));
    assert_eq!(player.core.state().queue.entries().len(), 1);
}

#[test]
fn an_entry_with_a_track_removed_is_restored_without_it() {
    let mut player = Player::playing();
    player.send(Command::RemoveTrack(player.id(0), 1, "A/X/X2.flac".into()));
    let player = player.restart();
    let queue = &player.core.state().queue;
    let titles: Vec<String> = queue.entries()[0].tracks().iter().map(|track| track.title().to_string()).collect();
    assert_eq!(titles, ["X1", "X3"]);
    assert_eq!(*queue.entries()[0].item(), Enqueue::Album("A/X".into()));
}

#[test]
fn removing_the_current_entry_moves_on() {
    let mut player = Player::playing();
    player.finish();
    player.send(Command::Remove(player.id(0)));
    player.assert_playing("Y1", Some("Y2"));
    player.send(Command::Remove(player.id(0)));
    player.assert_ended();
}

#[test]
fn clearing_stops() {
    let mut player = Player::playing();
    player.send(Command::Clear);
    player.assert_ended();
    player.enqueue("Y", None);
    player.send(Command::Play);
    player.assert_playing("Y1", Some("Y2"));
}

#[test]
fn commands_after_a_boundary_but_before_its_event() {
    let mut player = Player::playing();
    player.output.finish();
    // The output is already playing X2, but the core hasn't been told.
    player.enqueue("Y", None);
    player.assert_playing("X2", Some("X3"));
    player.deliver();
    player.assert_playing("X2", Some("X3"));
    assert_eq!(player.history(), ["X1"]);

    player.output.finish();
    player.send(Command::Next);
    player.assert_playing("Y1", Some("Y2"));
    player.deliver();
    player.assert_playing("Y1", Some("Y2"));
}

#[test]
fn adding_after_the_last_track_ends_but_before_its_event() {
    let mut player = Player::new();
    player.enqueue("Y", None);
    player.send(Command::Play);
    player.finish();
    player.assert_playing("Y2", None);
    player.output.finish();
    player.enqueue("X", None);
    player.deliver();
    player.assert_playing("X1", Some("X2"));
    assert_eq!(player.history(), ["Y1", "Y2"]);
}

#[test]
fn unplayable_tracks_are_skipped_when_reached() {
    let mut player = Player::new();
    player.enqueue("X", None);
    player.enqueue("Y", None);
    player.delete("A/X/X2.flac");
    player.files.write("A/X/X3.flac", "not audio");
    player.send(Command::Play);
    player.assert_playing("X1", Some("Y1"));
    assert!(player.skipped().is_empty());
    player.finish();
    player.assert_playing("Y1", Some("Y2"));
    assert_eq!(player.skipped(), ["A/X/X2.flac", "A/X/X3.flac"]);
    assert_eq!(player.history(), ["X1"]);

    player.send(Command::Previous);
    player.assert_playing("X1", Some("Y1"));
    assert_eq!(player.skipped(), ["A/X/X3.flac", "A/X/X2.flac"]);
    player.send(Command::Next);
    player.assert_playing("Y1", Some("Y2"));
}

#[test]
fn going_back_past_an_unplayable_first_track_goes_forward() {
    let mut player = Player::playing();
    player.finish();
    player.delete("A/X/X1.flac");
    player.send(Command::Previous);
    player.assert_playing("X2", Some("X3"));
}

#[test]
fn a_queue_of_unplayable_tracks_ends() {
    let mut player = Player::new();
    player.enqueue("Y", None);
    player.delete("A/Y/Y1.flac");
    player.delete("A/Y/Y2.flac");
    player.send(Command::Play);
    player.assert_ended();
    assert_eq!(player.skipped().len(), 2);
}

#[test]
fn trailing_unplayable_tracks_are_skipped_at_the_end() {
    let mut player = Player::new();
    player.enqueue("Y", None);
    player.delete("A/Y/Y2.flac");
    player.send(Command::Play);
    player.finish();
    player.assert_ended();
    assert_eq!(player.skipped(), ["A/Y/Y2.flac"]);
}

#[test]
fn files_do_not_change_once_read() {
    let mut player = Player::playing();
    player.delete("A/X/X1.flac");
    player.delete("A/X/X2.flac");
    player.send(Command::Seek(Duration::from_millis(100)));
    player.enqueue("Y", None);
    player.assert_playing("X1", Some("X2"));
    player.finish();
    player.assert_playing("X2", Some("X3"));
    assert!(player.skipped().is_empty());
}

#[test]
fn records_once_past_the_threshold() {
    let mut player = Player::playing();
    player.play_to(999);
    assert!(player.history().is_empty());
    assert_eq!(player.core.state().recorded, 0);
    player.play_to(1000);
    assert_eq!(player.history(), ["X1"]);
    assert_eq!(player.core.state().recorded, 1);
    player.send(Command::Seek(Duration::ZERO));
    player.play_to(1500);
    player.finish();
    assert_eq!(player.history(), ["X1"]);
    assert_eq!(player.core.state().recorded, 1);
}

#[test]
fn seeking_past_the_threshold_records() {
    let mut player = Player::playing();
    player.send(Command::Seek(Duration::from_millis(1500)));
    assert_eq!(player.history(), ["X1"]);
}

#[test]
fn skipping_before_the_threshold_does_not_record() {
    let mut player = Player::playing();
    player.play_to(900);
    player.send(Command::Next);
    player.play_to(900);
    player.send(Command::Remove(player.id(0)));
    assert!(player.history().is_empty());
}

#[test]
fn finishing_a_short_track_records() {
    let mut player = Player::playing();
    player.core.save_progress();
    let Player { files, .. } = player;
    let config = Config { history_threshold: Duration::from_secs(30), ..Config::default() };
    let mut player = Player::open(files, config);
    player.send(Command::Play);
    player.play_to(1999);
    assert!(player.history().is_empty());
    player.finish();
    assert_eq!(player.history(), ["X1"]);
}

#[test]
fn each_playthrough_records() {
    let mut player = Player::playing();
    player.play_to(1500);
    player.send(Command::Next);
    player.play_to(1500);
    player.send(Command::Previous);
    player.play_to(1500);
    assert_eq!(player.history(), ["X1", "X2", "X1"]);
}

#[test]
fn restarting_restores_the_queue_and_position() {
    let mut player = Player::playing();
    player.finish();
    player.send(Command::Decompose(player.id(1)));
    player.play_to(1500);

    let mut player = player.restart();
    assert_eq!(player.current().as_deref(), Some("X2"));
    assert_eq!(player.core.position(), Duration::from_millis(1500));
    assert!(player.core.state().paused);
    assert_eq!(player.core.state().queue.entries().len(), 3);
    player.send(Command::Play);
    player.assert_playing("X2", Some("X3"));
    assert_eq!(player.core.position(), Duration::from_millis(1500));
    // It was already recorded before restarting.
    player.play_to(1900);
    player.finish();
    assert_eq!(player.history(), ["X1", "X2"]);
}

#[test]
fn the_position_is_saved_when_asked_between_regular_saves() {
    let mut player = Player::playing();
    player.play_to(1500);
    player.send(Command::SaveProgress);
    player.assert_playing("X1", Some("X2"));
    player.output.0.borrow_mut().position = Duration::from_millis(1800);

    // Ended without saving, as the system may end the app.
    let Player { files, library, core, .. } = player;
    drop((library, core));
    let player = Player::open(files, Player::config());
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert_eq!(player.core.position(), Duration::from_millis(1500));
}

#[test]
fn a_lost_device_is_reopened_and_plays_on_where_it_was() {
    let mut player = Player::playing();
    player.play_to(500);
    player.assert_playing("X1", Some("X2"));
    player.core.audio(AudioEvent::Lost("disconnected".to_owned()));
    player.deliver();

    assert_eq!(player.output.0.borrow().reopened, 1);
    player.assert_playing("X1", Some("X2"));
    assert_eq!(player.output.0.borrow().position, Duration::from_millis(500));
    assert!(player.notices.lock().unwrap().is_empty());

    // Paused, it stays paused.
    player.send(Command::Pause);
    player.core.audio(AudioEvent::Lost("disconnected".to_owned()));
    assert_eq!(player.output.playing().as_deref(), Some("X1"));
    assert!(player.output.0.borrow().paused);
    assert!(player.core.state().paused);
}

#[test]
fn the_device_is_released_while_paused_and_plays_on_where_it_was() {
    let config = Config { release_when_paused: true, ..Player::config() };
    let mut player = Player::new().restart_with(config);
    player.enqueue("X", None);
    player.send(Command::Play);
    player.play_to(500);
    player.assert_playing("X1", Some("X2"));

    let released = player.output.0.borrow().released;
    player.send(Command::Pause);
    assert_eq!(player.output.0.borrow().released, released + 1);
    assert_eq!((player.output.playing(), player.output.next()), (None, None));
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert_eq!(player.core.position(), Duration::from_millis(500));

    // Seeking while released only moves where it will play from.
    player.send(Command::Seek(Duration::from_millis(800)));
    assert_eq!(player.output.playing(), None);

    player.send(Command::Play);
    player.assert_playing("X1", Some("X2"));
    assert_eq!(player.output.0.borrow().position, Duration::from_millis(800));
    // It was the same playthrough, so it's recorded once.
    player.play_to(1500);
    player.finish();
    assert_eq!(player.history(), ["X1"]);
}

#[test]
fn without_a_device_to_reopen_it_pauses_where_it_was() {
    let mut player = Player::playing();
    player.play_to(500);
    player.output.0.borrow_mut().no_device = true;
    player.core.audio(AudioEvent::Lost("disconnected".to_owned()));

    assert_eq!(player.output.playing(), None);
    assert!(player.core.state().paused);
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert_eq!(player.core.position(), Duration::from_millis(500));
    assert_eq!(*player.notices.lock().unwrap(), [Notice::Device { error: "can't open the audio device: no device".to_owned() }]);

    // Playing tries again, once there is one.
    player.output.0.borrow_mut().no_device = false;
    player.send(Command::Play);
    player.assert_playing("X1", Some("X2"));
    assert_eq!(player.output.0.borrow().position, Duration::from_millis(500));
}

#[test]
fn seeking_before_playing_a_restored_track() {
    let mut player = Player::playing();
    player.play_to(500);
    let mut player = player.restart();
    player.send(Command::Seek(Duration::from_millis(200)));
    assert_eq!(player.core.position(), Duration::from_millis(200));
    player.send(Command::Play);
    assert_eq!(player.core.position(), Duration::from_millis(200));
}

#[test]
fn restoring_drops_missing_tracks() {
    let player = Player::playing();
    player.delete("A/X/X1.flac");
    let player = player.restart();
    assert_eq!(player.current().as_deref(), Some("X2"));
    assert_eq!(
        *player.notices.lock().unwrap(),
        [Notice::Missing { track: "A/X/X1.flac".into() }],
    );
    let player = player.restart();
    assert_eq!(player.current().as_deref(), Some("X2"));
    assert!(player.notices.lock().unwrap().is_empty());
}

#[test]
fn setting_the_queue_aside_pauses_at_the_first_track_and_bringing_it_back_restores_it() {
    let mut player = Player::playing();
    player.play_to(500);
    let entries = player.track_entries(&["Y2", "X3"]);
    player.send(Command::SetAside(entries));
    assert_eq!(player.current().as_deref(), Some("Y2"));
    assert!(player.core.state().paused);
    assert_eq!((player.output.playing(), player.core.position()), (None, Duration::ZERO));
    player.send(Command::Play);
    player.assert_playing("Y2", Some("X3"));

    // Setting another aside keeps the first queue aside.
    let entries = player.track_entries(&["Y1"]);
    player.send(Command::SetAside(entries));
    assert_eq!(player.current().as_deref(), Some("Y1"));
    assert!(player.core.state().paused);

    player.send(Command::BringBack);
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert!(player.core.state().paused);
    assert_eq!((player.output.playing(), player.core.position()), (None, Duration::from_millis(500)));
    assert_eq!(player.core.state().queue.entries().len(), 2);
    player.send(Command::Play);
    player.assert_playing("X1", Some("X2"));
    assert_eq!(player.core.position(), Duration::from_millis(500));
    // Bringing back with nothing aside does nothing.
    player.send(Command::BringBack);
    player.assert_playing("X1", Some("X2"));
}

#[test]
fn replacing_keeps_the_current_track_playing() {
    let mut player = Player::new();
    let entries = player.track_entries(&["X1", "X2", "Y1"]);
    player.send(Command::SetAside(entries));
    player.send(Command::Play);
    player.play_to(500);
    player.assert_playing("X1", Some("X2"));

    let entries = player.track_entries(&["Y1", "X1"]);
    player.send(Command::Replace(entries));
    player.assert_playing("X1", None);
    assert_eq!(player.core.position(), Duration::from_millis(500));

    // Without it, the track that took its place plays.
    let entries = player.track_entries(&["Y1", "Y2"]);
    player.send(Command::Replace(entries));
    player.assert_playing("Y2", None);
    assert_eq!(player.core.position(), Duration::ZERO);
}

#[test]
fn the_queue_put_aside_is_the_one_saved() {
    let mut player = Player::playing();
    player.play_to(500);
    let entries = player.track_entries(&["Y2"]);
    player.send(Command::SetAside(entries));
    player.send(Command::Play);
    player.play_to(1500);

    let mut player = player.restart();
    assert_eq!(player.current().as_deref(), Some("X1"));
    assert_eq!(player.core.position(), Duration::from_millis(500));
    assert_eq!(player.core.state().queue.entries().len(), 2);
    // Y2 was still recorded, as it played past the threshold.
    assert_eq!(player.history(), ["Y2"]);
}

#[test]
fn closing_the_library_saves_the_queue_then_empties_it() {
    let mut player = Player::playing();
    player.send(Command::Seek(Duration::from_millis(500)));
    player.send(Command::CloseLibrary);
    let state = player.core.state();
    assert_eq!(state.root, None);
    assert!(state.queue.entries().is_empty());
    assert!(state.paused);
    assert!(player.output.0.borrow().playing.is_none());

    let open = open_library(&mut player.library);
    player.send(Command::OpenLibrary(Box::new(open)));
    let state = player.core.state();
    assert_eq!(state.root.as_deref(), Some(player.library.root()));
    assert_eq!(state.current_track().unwrap().title().as_str(), "X1");
    assert_eq!(player.core.position(), Duration::from_millis(500));
    assert!(state.paused);
}

#[test]
fn opening_another_library_closes_the_first() {
    let mut player = Player::playing();
    let other = Fixture::new();
    other.track("B/Z/Z1.flac", &[("TITLE", "Z1")]);
    let (mut other_library, _) = other.scan();
    player.send(Command::OpenLibrary(Box::new(open_library(&mut other_library))));
    let state = player.core.state();
    assert_eq!(state.root.as_deref(), Some(other_library.root()));
    assert!(state.queue.entries().is_empty());
    assert!(player.output.0.borrow().playing.is_none());

    // The first library's queue was saved as it closed.
    let player = player.restart();
    assert_eq!(player.core.state().current_track().unwrap().title().as_str(), "X1");
}

#[test]
fn runs_on_its_own_thread() {
    use super::Player as Threaded;

    let files = Fixture::new();
    files.track("A/X/X1.flac", &[("TITLE", "X1")]);
    let (mut library, _) = files.scan();
    let settings = Settings::open(&files.app_dir()).unwrap();
    let player = Threaded::spawn(Config::default(), settings, |_| Ok(FakeOutput::default())).unwrap();
    let open = Box::new(open_library(&mut library));
    player.commands().send(Command::OpenLibrary(open)).unwrap();

    let item = Enqueue::Album("A/X".into()).shuffled();
    let entry = Entry::resolve(item, &mut library).unwrap().0.unwrap();
    player.commands().send(Command::Enqueue(entry, None)).unwrap();
    player.commands().send(Command::Play).unwrap();
    let commands = player.commands().clone();
    let state = player.state();
    // Shutting down waits for the core, which handles every command first.
    player.shutdown();
    assert!(!state.borrow().paused);
    assert_eq!(state.borrow().current_track().unwrap().title().as_str(), "X1");
    assert!(commands.send(Command::Pause).is_err());
    // Dropping after shutting down does nothing more.
    drop(player);
}
