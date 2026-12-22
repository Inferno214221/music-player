use std::{mem, path::Path, sync::Arc, time::{Duration, Instant}};

use diesel::QueryResult;

use super::{Command, Config, Notice, OpenLibrary, PlayerState};
use crate::{app_data::Settings, audio::{Audio, AudioEvent, Output, OutputError, SourceId, Volume}, history::History, model::TrackPath, queue::{Queue, Slot}, state::{Progress, State}};

impl Volume {
    /// The volume's name in the settings.
    const SETTING: &str = "volume";

    /// The saved volume, or full if none can be read.
    fn load(settings: &mut Settings) -> Self {
        settings.get(Self::SETTING).ok().flatten()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|position| position.is_finite())
            .map_or(Volume::FULL, Volume::new)
    }

    fn save(self, settings: &mut Settings) -> QueryResult<()> {
        settings.set(Self::SETTING, &self.position().to_string())
    }
}

/// What will follow the current track. Doesn't outlive an edit to the queue.
struct Upcoming {
    /// Tracks before it that couldn't be played.
    skipped: Vec<Notice>,
    /// `None` if the queue ends instead.
    next: Option<Next>,
}

/// A track that the output will play without a gap.
struct Next {
    slot: Slot,
    source: SourceId,
}

/// A file that was read early.
struct Loaded {
    track: TrackPath,
    audio: Audio,
}

/// A queue that was put aside, such as while a playlist is edited in its place.
struct Aside {
    queue: Queue,
    /// How far through its current track it was.
    progress: Progress,
}

/// What the core has of the library that is open.
struct LibraryStores {
    root: Arc<Path>,
    history: History,
    state: State,
}

/// Which way to go from a track that can't be played.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Forward,
    Back,
}

/// The player's logic. It does nothing by itself, so it can be tested without threads or a device.
pub(super) struct Core<O> {
    config: Config,
    output: O,
    /// Without one, the queue is empty.
    library: Option<LibraryStores>,
    settings: Settings,
    notify: Box<dyn Fn(Notice) + Send>,

    queue: Queue,
    /// The queue that was put aside, which is saved instead of `queue` while there is one.
    aside: Option<Aside>,
    paused: bool,
    volume: Volume,
    seeks: u64,
    recorded: u64,
    /// The position is only up to date while nothing is playing.
    progress: Progress,
    /// The current track, if the output has it.
    playing: Option<SourceId>,
    current: Option<Loaded>,
    upcoming: Option<Upcoming>,
    /// The next file, which is kept even if what is upcoming changes.
    next: Option<Loaded>,

    changed: bool,
    last_saved: Instant,
}

impl<O: Output> Core<O> {
    /// A core with no library open, which saves the volume to `settings`.
    pub fn new(
        config: Config,
        mut output: O,
        mut settings: Settings,
        notify: impl Fn(Notice) + Send + 'static,
    ) -> Self {
        let volume = config.volume.unwrap_or_else(|| Volume::load(&mut settings));
        output.set_volume(volume);
        // It starts paused.
        if config.release_when_paused {
            output.release();
        }
        Core {
            config,
            output,
            library: None,
            settings,
            notify: Box::new(notify),
            queue: Queue::default(),
            aside: None,
            paused: true,
            volume,
            seeks: 0,
            recorded: 0,
            progress: Progress::default(),
            playing: None,
            current: None,
            upcoming: None,
            next: None,
            changed: true,
            last_saved: Instant::now(),
        }
    }

    /// Closes any library that is open, then opens this one, paused, with its saved queue.
    fn open_library(&mut self, open: OpenLibrary) {
        self.close_library();
        let OpenLibrary { root, history, state, saved } = open;
        self.library = Some(LibraryStores { root, history, state });
        self.queue = saved.queue;
        self.progress = saved.progress;
        self.seeks += 1;
        let restored_all = saved.missing.is_empty();
        for track in saved.missing {
            (self.notify)(Notice::Missing { track });
        }
        if !restored_all {
            // Progress is saved by index, so the entries must match.
            self.save();
        }
    }

    /// Saves the queue and stops playback, then closes the library that is open, if any, leaving the
    /// queue empty and paused.
    fn close_library(&mut self) {
        if self.library.is_none() {
            return;
        }
        self.save();
        self.queue = Queue::default();
        self.aside = None;
        self.progress = Progress::default();
        // Pauses too, as the queue is now empty.
        self.finish_output();
        self.next = None;
        self.seeks += 1;
        self.library = None;
    }

    pub fn state(&self) -> PlayerState {
        PlayerState {
            root: self.library.as_ref().map(|library| Arc::clone(&library.root)),
            queue: Arc::new(self.queue.clone()),
            paused: self.paused,
            volume: self.volume,
            seeks: self.seeks,
            recorded: self.recorded,
        }
    }

    /// Whether the state has changed since this was last called.
    pub fn take_changed(&mut self) -> bool {
        mem::take(&mut self.changed)
    }

    pub fn position(&self) -> Duration {
        match self.playing {
            Some(_) => self.output.position(),
            None => self.progress.position,
        }
    }

    pub fn command(&mut self, command: Command) {
        let keeps_upcoming = matches!(
            command,
            Command::Play
                | Command::Pause
                | Command::PlayPause
                | Command::SetVolume(_)
                | Command::SaveProgress
        );
        if !keeps_upcoming {
            // Afterwards, anything upcoming hasn't started, so the queue's current track is the
            // one that is playing.
            self.withdraw_upcoming();
        }
        match command {
            Command::OpenLibrary(open) => self.open_library(*open),
            Command::CloseLibrary => self.close_library(),
            Command::Play => self.set_paused(false),
            Command::Pause => self.set_paused(true),
            Command::PlayPause => self.set_paused(!self.paused),
            Command::Stop => {
                self.set_paused(true);
                self.seek(Duration::ZERO);
            },
            Command::SetVolume(volume) => {
                self.volume = volume;
                self.output.set_volume(volume);
            },
            Command::Next => self.go(Direction::Forward, Queue::advance),
            Command::Previous => self.go(Direction::Back, Queue::back),
            Command::Seek(position) => self.seek(position),
            Command::Select(id, track) => {
                if let Some(entry) = self.queue.index_of(id) {
                    let slot = Slot { entry, track };
                    if self.queue.track(slot).is_some() {
                        self.queue.select(slot);
                        self.track_changed(Direction::Forward);
                    }
                }
            },
            Command::Enqueue(entry, next) => {
                let nothing_current = self.queue.current_index().is_none();
                match next.and_then(|next| self.queue.index_of(next)) {
                    Some(index) => self.queue.insert(index, entry),
                    None => self.queue.push(entry),
                }
                // The new entry became current, which starts a playthrough, while still paused.
                if nothing_current {
                    self.track_changed(Direction::Forward);
                }
                self.save();
            },
            Command::Remove(id) => {
                if self.queue.remove(id) {
                    self.track_changed(Direction::Forward);
                }
                self.save();
            },
            Command::RemoveTrack(id, index, path) => {
                if self.queue.remove_track(id, index, &path) {
                    self.track_changed(Direction::Forward);
                }
                self.save();
            },
            Command::Move(id, index) => {
                self.queue.move_to(id, index);
                self.save();
            },
            Command::Decompose(id) => {
                self.queue.decompose(id);
                self.save();
            },
            Command::Clear => {
                self.queue.clear();
                self.track_changed(Direction::Forward);
                self.save();
            },
            Command::SetAside(entries) => {
                if self.aside.is_none() {
                    let progress = Progress { position: self.position(), ..self.progress };
                    let queue = mem::take(&mut self.queue);
                    self.aside = Some(Aside { queue, progress });
                }
                self.queue = Queue::restore(entries, Some(0));
                self.set_paused(true);
                self.track_changed(Direction::Forward);
                self.save();
            },
            Command::Replace(entries) => {
                if !self.queue.replace(entries) {
                    self.track_changed(Direction::Forward);
                }
                self.save();
            },
            Command::BringBack => {
                if let Some(Aside { queue, progress }) = self.aside.take() {
                    self.set_paused(true);
                    self.queue = queue;
                    self.finish_output();
                    self.progress = progress;
                    self.seeks += 1;
                    self.save();
                }
            },
            Command::SaveProgress => self.save_progress(),
        }
        self.prepare_upcoming();
        self.record_past_threshold();
        self.changed = true;
    }

    pub fn audio(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Started(source) => {
                let is_next = self.upcoming.as_ref()
                    .and_then(|upcoming| upcoming.next.as_ref())
                    .is_some_and(|next| next.source == source);
                if is_next && let Some(upcoming) = self.upcoming.take() {
                    self.cross_boundary(upcoming);
                    self.prepare_upcoming();
                }
            },
            AudioEvent::Ended(source) => {
                let is_last = self.upcoming.as_ref().is_some_and(|upcoming| upcoming.next.is_none());
                if self.playing == Some(source) && is_last
                    && let Some(upcoming) = self.upcoming.take()
                {
                    self.cross_boundary(upcoming);
                }
            },
            AudioEvent::Failed(error) => (self.notify)(Notice::Device { error }),
            AudioEvent::Lost(_) => self.reopen(),
        }
    }

    /// Opens the device again after it was lost, such as when audio moved to Bluetooth headphones,
    /// and carries on from where it was, paused or not.
    fn reopen(&mut self) {
        // What was next is lost with the device, and prepared again on the new one.
        self.withdraw_upcoming();
        let position = self.position();
        if let Err(error) = self.output.reopen() {
            self.stop_without_device(position, error);
            return;
        }
        if let (Some(_), Some(current)) = (self.playing, &self.current) {
            match self.output.start(&current.audio, position, self.paused) {
                Ok(source) => self.playing = Some(source),
                Err(error) => {
                    self.stop_without_device(position, error);
                    return;
                },
            }
        }
        self.prepare_upcoming();
    }

    /// Pauses where it was, as the device couldn't be reopened, so that playing tries again.
    fn stop_without_device(&mut self, position: Duration, error: OutputError) {
        (self.notify)(Notice::Device { error: error.to_string() });
        self.finish_output();
        self.progress.position = position;
        self.paused = true;
        self.changed = true;
    }

    /// Does whatever depends on the position. Called regularly.
    pub fn tick(&mut self) {
        self.record_past_threshold();
        let playing = self.playing.is_some() && !self.paused;
        if playing && self.last_saved.elapsed() >= self.config.save_interval {
            self.save_progress();
        }
    }

    pub fn save_progress(&mut self) {
        let progress = self.progress_to_save();
        // The one put aside, if there is one.
        let queue = self.aside.as_ref().map_or(&self.queue, |aside| &aside.queue);
        let result = match &mut self.library {
            Some(library) => library.state.save_progress(queue, progress),
            None => Ok(()),
        };
        self.saved(result);
    }

    fn save(&mut self) {
        let progress = self.progress_to_save();
        let queue = self.aside.as_ref().map_or(&self.queue, |aside| &aside.queue);
        let result = match &mut self.library {
            Some(library) => library.state.save(queue, progress),
            None => Ok(()),
        };
        self.saved(result);
    }

    /// The progress of the queue that is saved, which is the one put aside if there is one.
    fn progress_to_save(&self) -> Progress {
        match &self.aside {
            Some(aside) => aside.progress,
            None => Progress { position: self.position(), ..self.progress },
        }
    }

    /// Finishes saving the queue, given how that went, by saving the volume too, which is shared
    /// between libraries, and so is saved even without one open.
    fn saved(&mut self, result: QueryResult<()>) {
        self.last_saved = Instant::now();
        if let Err(error) = result {
            (self.notify)(Notice::State { error: error.to_string() });
        }
        if let Err(error) = self.volume.save(&mut self.settings) {
            (self.notify)(Notice::Volume { error: error.to_string() });
        }
    }

    fn set_paused(&mut self, paused: bool) {
        let paused = paused || self.queue.current_track().is_none();
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        if paused && self.config.release_when_paused {
            self.release_output();
        }
        if !paused && self.playing.is_none() {
            self.start(Direction::Forward);
        }
        self.output.set_paused(self.paused);
        self.save_progress();
    }

    /// Closes the device while paused, keeping the position, so that playing starts the track again
    /// there, as it does after a restart.
    fn release_output(&mut self) {
        self.withdraw_upcoming();
        let position = self.position();
        self.output.release();
        self.playing = None;
        self.current = None;
        self.progress.position = position;
    }

    fn go(&mut self, direction: Direction, step: impl FnOnce(&mut Queue)) {
        let before = self.queue.current_slot();
        step(&mut self.queue);
        if self.queue.current_slot() != before {
            self.track_changed(direction);
        }
    }

    fn seek(&mut self, position: Duration) {
        let Some(track) = self.queue.current_track() else { return };
        let position = position.min(*track.duration());
        match (self.playing, &self.current) {
            (Some(_), Some(current)) => {
                match self.output.start(&current.audio, position, self.paused) {
                    Ok(source) => self.playing = Some(source),
                    Err(error) => {
                        (self.notify)(Notice::Seek { error: error.to_string() });
                        // So that whatever showed the position sought, such as a seek bar, shows
                        // the position again, which hasn't changed.
                        self.seeks += 1;
                        return;
                    },
                }
            },
            _ => self.progress.position = position,
        }
        self.seeks += 1;
        self.save_progress();
    }

    /// Starts a new playthrough, after the current track was changed by something other than the
    /// last one ending.
    fn track_changed(&mut self, direction: Direction) {
        self.progress = Progress::default();
        self.playing = None;
        self.current = None;
        self.seeks += 1;
        if self.paused || self.queue.current_track().is_none() {
            self.finish_output();
        } else {
            self.start(direction);
        }
        self.save_progress();
    }

    /// Stops the output, closing the device if paused and it's released while paused. At the end of
    /// the queue, the player becomes paused.
    fn finish_output(&mut self) {
        self.playing = None;
        self.current = None;
        self.paused |= self.queue.current_track().is_none();
        if self.paused && self.config.release_when_paused {
            self.output.release();
        } else {
            self.output.stop();
        }
    }

    /// Plays the current track, or the first after it that can be.
    fn start(&mut self, mut direction: Direction) {
        while let Some(track) = self.queue.current_track() {
            let path = track.path().clone();
            let started = self.load(&path).and_then(|loaded| {
                match self.output.start(&loaded.audio, self.progress.position, false) {
                    Ok(source) => Ok((loaded, source)),
                    Err(error) => Err(error.to_string()),
                }
            });
            match started {
                Ok((loaded, source)) => {
                    self.playing = Some(source);
                    self.current = Some(loaded);
                    return;
                },
                Err(error) => {
                    (self.notify)(Notice::Skipped { track: path, error });
                    self.progress = Progress::default();
                    let before = self.queue.current_slot();
                    if direction == Direction::Back {
                        self.queue.back();
                        if self.queue.current_slot() == before {
                            direction = Direction::Forward;
                        }
                    }
                    if direction == Direction::Forward {
                        self.queue.advance();
                    }
                },
            }
        }
        self.finish_output();
    }

    /// Reads a file, unless it was already read early.
    fn load(&mut self, track: &TrackPath) -> Result<Loaded, String> {
        match self.next.take() {
            Some(next) if next.track == *track => Ok(next),
            _ => {
                let library = self.library.as_ref().ok_or("no library is open")?;
                match Audio::load(&library.root, track) {
                    Ok(audio) => Ok(Loaded { track: track.clone(), audio }),
                    Err(error) => Err(error.to_string()),
                }
            },
        }
    }

    /// Gives the output the first track after the current one that can be played.
    fn prepare_upcoming(&mut self) {
        let Some(mut slot) = self.queue.current_slot() else { return };
        if self.playing.is_none() || self.upcoming.is_some() {
            return;
        }
        let mut skipped = Vec::new();
        let mut next = None;
        while let Some(after) = self.queue.slot_after(slot) {
            slot = after;
            let Some(path) = self.queue.track(slot).map(|track| track.path().clone()) else { break };
            let prepared = self.load(&path).and_then(|loaded| {
                match self.output.set_next(&loaded.audio) {
                    Ok(source) => Ok((loaded, source)),
                    Err(error) => Err(error.to_string()),
                }
            });
            match prepared {
                Ok((loaded, source)) => {
                    self.next = Some(loaded);
                    next = Some(Next { slot, source });
                    break;
                },
                Err(error) => skipped.push(Notice::Skipped { track: path, error }),
            }
        }
        self.upcoming = Some(Upcoming { skipped, next });
    }

    /// Takes back what is upcoming so that the queue can be edited. If it has already started, its
    /// event is still on the way, so this moves on to it first.
    fn withdraw_upcoming(&mut self) {
        let Some(upcoming) = self.upcoming.take() else { return };
        if upcoming.next.is_some() && !self.output.take_next() {
            self.cross_boundary(upcoming);
        }
    }

    /// Moves to what was upcoming, now that the current track has ended.
    fn cross_boundary(&mut self, upcoming: Upcoming) {
        self.record();
        for notice in upcoming.skipped {
            (self.notify)(notice);
        }
        self.progress = Progress::default();
        match upcoming.next {
            Some(next) => {
                self.queue.select(next.slot);
                self.playing = Some(next.source);
                self.current = self.next.take();
            },
            None => {
                self.queue.select_end();
                self.finish_output();
            },
        }
        self.save_progress();
        self.changed = true;
    }

    fn record_past_threshold(&mut self) {
        if self.playing.is_some() && self.position() >= self.config.history_threshold {
            self.record();
        }
    }

    /// Adds the current track to the history, unless this playthrough already is.
    fn record(&mut self) {
        let Some(track) = self.queue.current_track().map(Arc::clone) else { return };
        let Some(library) = &mut self.library else { return };
        if mem::replace(&mut self.progress.recorded, true) {
            return;
        }
        match library.history.record(track.path()) {
            Ok(()) => {
                self.recorded += 1;
                self.changed = true;
            },
            Err(error) => (self.notify)(Notice::History { error: error.to_string() }),
        }
        self.save_progress();
    }
}
