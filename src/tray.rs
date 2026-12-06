//! The tray icon, through the StatusNotifierItem D-Bus protocol.

use ksni::{Handle, MenuItem, ToolTip, TrayMethods, menu::StandardItem};
use tokio::sync::{mpsc, watch};

use crate::{model::ArcStr, player::{Command, Commands, Player, PlayerState}};

/// What the tray icon asks the app to do. Playback is controlled without the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayRequest {
    /// Shows the window if it's hidden, or hides it.
    ToggleWindow,
    Quit,
}

/// The tray icon, which follows the player and whether the window is shown.
pub struct TrayIcon {
    handle: Handle<Item>,
    state: watch::Receiver<PlayerState>,
    window_shown: watch::Receiver<bool>,
}

/// What the tray icon shows of the player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Playing {
    track: Option<TrackText>,
    paused: bool,
}

/// What the tray icon shows of the current track.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TrackText {
    title: ArcStr,
    artist: ArcStr,
}

impl Playing {
    fn of(state: &PlayerState) -> Self {
        Playing {
            track: state.current_track().map(|track| TrackText {
                title: track.title().clone(),
                artist: track.artist_text().clone(),
            }),
            paused: state.paused,
        }
    }
}

/// What the tray icon shows, which ksni reads.
struct Item {
    commands: Commands,
    requests: mpsc::UnboundedSender<TrayRequest>,
    playing: Playing,
    window_shown: bool,
}

impl TrayIcon {
    /// Shows the tray icon, which controls `player`, and sends what else it's asked to do to
    /// `requests`.
    pub async fn spawn(
        player: &Player,
        window_shown: watch::Receiver<bool>,
        requests: mpsc::UnboundedSender<TrayRequest>,
    ) -> Result<Self, ksni::Error> {
        let state = player.state();
        let item = Item {
            commands: player.commands().clone(),
            requests,
            playing: Playing::of(&state.borrow()),
            window_shown: *window_shown.borrow(),
        };
        let handle = item.spawn().await?;
        Ok(TrayIcon { handle, state, window_shown })
    }

    /// Publishes changes until the player stops or whatever sends whether the window is shown does.
    pub async fn run(mut self) {
        let mut playing = Playing::of(&self.state.borrow_and_update());
        loop {
            tokio::select! {
                changed = self.state.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let now = Playing::of(&self.state.borrow_and_update());
                    // The state changes far more often than what the icon shows of it.
                    if now != playing {
                        playing = now.clone();
                        self.handle.update(|item| item.playing = now).await;
                    }
                },
                changed = self.window_shown.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let shown = *self.window_shown.borrow_and_update();
                    self.handle.update(|item| item.window_shown = shown).await;
                },
            }
        }
    }
}

impl Item {
    /// The receiver is only dropped as the app exits, so a failure is ignored.
    fn request(&self, request: TrayRequest) {
        let _ = self.requests.send(request);
    }

    /// The core only stops as the app exits, so a failure is ignored.
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// A menu item that does `action` when activated.
    fn action(label: &str, action: impl Fn(&Self) + Send + 'static) -> MenuItem<Self> {
        StandardItem {
            label: label.to_owned(),
            activate: Box::new(move |item: &mut Self| action(item)),
            ..StandardItem::default()
        }.into()
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").to_owned()
    }

    fn title(&self) -> String {
        "Music Player".to_owned()
    }

    /// A placeholder from the icon theme.
    fn icon_name(&self) -> String {
        "multimedia-audio-player".to_owned()
    }

    fn tool_tip(&self) -> ToolTip {
        let (title, description) = match &self.playing.track {
            Some(track) => (track.title.to_string(), escape_markup(&track.artist)),
            None => (self.title(), String::new()),
        };
        ToolTip { title, description, ..ToolTip::default() }
    }

    /// Usually a left click.
    fn activate(&mut self, _x: i32, _y: i32) {
        self.request(TrayRequest::ToggleWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let play_pause = if self.playing.track.is_some() && !self.playing.paused { "Pause" } else { "Play" };
        let toggle = if self.window_shown { "Hide Window" } else { "Show Window" };
        vec![
            Self::action(play_pause, |item| item.send(Command::PlayPause)),
            Self::action("Next", |item| item.send(Command::Next)),
            Self::action("Previous", |item| item.send(Command::Previous)),
            MenuItem::Separator,
            Self::action(toggle, |item| item.request(TrayRequest::ToggleWindow)),
            MenuItem::Separator,
            Self::action("Quit", |item| item.request(TrayRequest::Quit)),
        ]
    }
}

/// Escapes text for the subset of HTML that a tooltip's description can contain.
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
