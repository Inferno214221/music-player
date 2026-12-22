mod core;

#[cfg(test)]
mod tests;

use std::{fmt, path::Path, sync::{Arc, Mutex, mpsc::{self, RecvTimeoutError}}, thread::{self, JoinHandle}, time::{Duration, Instant}};

use derive_more::{Display, Error};
use tokio::sync::{Mutex as AsyncMutex, mpsc as async_mpsc, watch};

use crate::{app_data::Settings, audio::{AudioEvent, AudioEvents, Output, OutputError, Volume}, history::History, model::TrackPath, queue::{Entry, EntryId, Play, Queue}, state::{Saved, State}};

use self::core::Core;

#[derive(Debug, Clone)]
pub struct Config {
    /// How far a track must play to be added to the history.
    pub history_threshold: Duration,
    /// How often the playback position is saved while playing.
    pub save_interval: Duration,
    /// The volume to start at, instead of the saved one.
    pub volume: Option<Volume>,
    /// Whether the audio device is closed while paused, and opened again to play. Otherwise, it
    /// plays silence, so the system and Bluetooth headphones take it to still be playing, and
    /// headphones send pause rather than play.
    pub release_when_paused: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            history_threshold: Duration::from_secs(30),
            save_interval: Duration::from_secs(5),
            volume: None,
            release_when_paused: true,
        }
    }
}

/// A library for the player core to open, with what it saves to and what was saved.
pub struct OpenLibrary {
    /// Absolute, so that the media controls can give covers' URLs.
    pub root: Arc<Path>,
    pub history: History,
    /// The library's queue and playback position.
    pub state: State,
    pub saved: Saved,
}

impl fmt::Debug for OpenLibrary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenLibrary").field("root", &self.root).finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum Command {
    /// Closes any library that is open, then opens this one, paused, with its saved queue.
    OpenLibrary(Box<OpenLibrary>),
    /// Saves the queue and stops playback, then closes the library, leaving the queue empty.
    CloseLibrary,
    Play,
    Pause,
    PlayPause,
    /// Pauses at the start of the current track.
    Stop,
    SetVolume(Volume),
    Next,
    Previous,
    /// Moves to a position in the current track.
    Seek(Duration),
    /// Moves to a track in the queue, by its index within an entry.
    Select(EntryId, usize),
    /// Adds an entry before another, or to the end if none is given or it has been removed.
    Enqueue(Entry, Option<EntryId>),
    Remove(EntryId),
    /// Removes a track from an entry, by its index, provided that it's still that track. The rest
    /// stay one entry.
    RemoveTrack(EntryId, usize, TrackPath),
    /// Moves an entry to an index.
    Move(EntryId, usize),
    Decompose(EntryId),
    Clear,
    /// Puts the queue aside with its position, unless one already is, and replaces it with these
    /// entries, paused at the first track. While a queue is aside, it is the one that is saved.
    SetAside(Vec<Entry>),
    /// Replaces every entry, keeping the current track playing if the new entries have it.
    Replace(Vec<Entry>),
    /// Brings back the queue that was put aside, paused where it was.
    BringBack,
    /// Saves the playback position now, rather than waiting for the next regular save, such as
    /// before the system may end the app.
    SaveProgress,
}

/// Something that the user is told about.
#[derive(Debug, Display, PartialEq, Eq)]
pub enum Notice {
    #[display("skipped {track}: {error}")]
    Skipped { track: TrackPath, error: String },
    #[display("removed {track} from the queue, because it isn't in the library")]
    Missing { track: TrackPath },
    #[display("can't seek: {error}")]
    Seek { error: String },
    #[display("can't add to the history: {error}")]
    History { error: String },
    #[display("can't save the queue: {error}")]
    State { error: String },
    #[display("can't save the volume: {error}")]
    Volume { error: String },
    #[display("audio device: {error}")]
    Device { error: String },
}

/// What the player is doing, apart from its position.
#[derive(Debug, Clone, Default)]
pub struct PlayerState {
    /// The root of the library that is open, if any.
    pub root: Option<Arc<Path>>,
    pub queue: Arc<Queue>,
    pub paused: bool,
    pub volume: Volume,
    /// Increases whenever the position changes by other than playing the current track, and whenever
    /// a seek fails, so that whatever showed the position sought shows the position again.
    pub seeks: u64,
    /// Increases whenever a play is added to the history.
    pub recorded: u64,
}

impl PlayerState {
    pub fn current_track(&self) -> Option<&Arc<Play>> {
        self.queue.current_track()
    }
}

enum Message {
    Command(Command),
    Audio(AudioEvent),
    Shutdown,
}

#[derive(Debug, Display, Error)]
#[display("the player core has stopped")]
pub struct PlayerStopped;

/// Sends commands to the player core. Cheap to clone.
#[derive(Clone)]
pub struct Commands(mpsc::Sender<Message>);

impl Commands {
    pub fn send(&self, command: Command) -> Result<(), PlayerStopped> {
        self.0.send(Message::Command(command)).map_err(|_| PlayerStopped)
    }
}

/// The player core, which runs on its own thread until this is shut down or dropped. Every method
/// takes `&self`, so it can be shared.
pub struct Player {
    commands: Commands,
    state: watch::Receiver<PlayerState>,
    position: watch::Receiver<Duration>,
    notices: AsyncMutex<async_mpsc::UnboundedReceiver<Notice>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Player {
    /// How often the position is updated.
    const TICK: Duration = Duration::from_millis(100);

    /// Starts the core, paused, with no library open. It saves the volume to `settings`, which are
    /// shared between libraries. The output is opened on the core's thread.
    pub fn spawn<O: Output>(
        config: Config,
        settings: Settings,
        open: impl FnOnce(AudioEvents) -> Result<O, OutputError> + Send + 'static,
    ) -> Result<Self, OutputError> {
        let (messages, received) = mpsc::channel();
        let (opened, result) = mpsc::channel();
        let (state_sender, state_receiver) = watch::channel(PlayerState::default());
        let (position_sender, position_receiver) = watch::channel(Duration::ZERO);
        let (notice_sender, notices) = async_mpsc::unbounded_channel();

        let audio = messages.clone();
        let events: AudioEvents = Arc::new(move |event| {
            // Only fails while shutting down.
            let _ = audio.send(Message::Audio(event));
        });
        let thread = thread::spawn(move || {
            let output = match open(events) {
                Ok(output) => output,
                Err(error) => {
                    let _ = opened.send(Err(error));
                    return;
                },
            };
            let mut core = Core::new(
                config, output, settings,
                // Notices are lost once the player is dropped.
                move |notice| { let _ = notice_sender.send(notice); },
            );
            state_sender.send_replace(core.state());
            position_sender.send_replace(core.position());
            let _ = opened.send(Ok(()));
            Self::run(&mut core, &received, &state_sender, &position_sender);
        });

        let player = Player {
            commands: Commands(messages),
            state: state_receiver,
            position: position_receiver,
            notices: AsyncMutex::new(notices),
            thread: Mutex::new(Some(thread)),
        };
        result.recv().unwrap_or_else(|_| {
            Err(OutputError::Device("the player core stopped while opening it".to_owned()))
        })?;
        Ok(player)
    }

    fn run<O: Output>(
        core: &mut Core<O>,
        received: &mpsc::Receiver<Message>,
        state: &watch::Sender<PlayerState>,
        position: &watch::Sender<Duration>,
    ) {
        let mut next_tick = Instant::now() + Self::TICK;
        loop {
            let remaining = next_tick.saturating_duration_since(Instant::now());
            match received.recv_timeout(remaining) {
                Ok(Message::Command(command)) => core.command(command),
                Ok(Message::Audio(event)) => core.audio(event),
                Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    core.tick();
                    next_tick = Instant::now() + Self::TICK;
                },
            }
            // Comes first, so that it is up to date for anything that awaits the state.
            position.send_if_modified(|current| {
                let new = core.position();
                std::mem::replace(current, new) != new
            });
            if core.take_changed() {
                state.send_replace(core.state());
            }
        }
        core.save_progress();
    }

    pub fn commands(&self) -> &Commands {
        &self.commands
    }

    pub fn state(&self) -> watch::Receiver<PlayerState> {
        self.state.clone()
    }

    pub fn position(&self) -> watch::Receiver<Duration> {
        self.position.clone()
    }

    /// Waits for a notice. If several tasks wait, each notice goes to only one of them.
    pub async fn next_notice(&self) -> Option<Notice> {
        self.notices.lock().await.recv().await
    }

    /// Stops the core, waiting for it to handle every command sent before, and to save its
    /// position. Later commands fail. Does nothing if it has already stopped.
    pub fn shutdown(&self) {
        let _ = self.commands.0.send(Message::Shutdown);
        let thread = self.thread.lock().expect("the core's handle is never poisoned").take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}
