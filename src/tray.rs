//! The tray icon, through the StatusNotifierItem D-Bus protocol.

use std::{path::Path, sync::Arc};

use image::{ImageReader, ImageResult, Rgba, imageops::FilterType};
use ksni::{Handle, Icon, MenuItem, ToolTip, TrayMethods, menu::StandardItem};
use tokio::sync::{mpsc, watch};

use crate::{model::{self, ArcStr}, player::{Command, Commands, Player, PlayerState}};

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
    /// The library's root.
    root: Arc<Path>,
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

    /// The current album's cover, relative to the library's root.
    fn cover(state: &PlayerState) -> Option<model::PathBuf> {
        state.current_track().and_then(|track| track.album().cover().cloned())
    }
}

/// The current album's cover, scaled for the tray icon.
#[derive(Debug, Clone)]
struct CoverIcon(Icon);

impl CoverIcon {
    /// The length of each side, in pixels. The panel scales it to fit.
    const SIZE: u32 = 64;

    /// Reads `cover` from the library at `root`, if there is one, on a blocking thread. A cover that
    /// can't be read is left out, and printed.
    async fn load(root: Arc<Path>, cover: Option<model::PathBuf>) -> Option<Self> {
        let cover = cover?;
        let path = root.join(&*cover);
        match tokio::task::spawn_blocking(move || Self::read(&path)).await {
            Ok(Ok(icon)) => Some(icon),
            Ok(Err(error)) => {
                eprintln!("can't show {} as the tray icon: {error}", cover.display());
                None
            },
            Err(_) => None,
        }
    }

    /// Reads the image at `path`, cropped to a square.
    fn read(path: &Path) -> ImageResult<Self> {
        let image = ImageReader::open(path)?.with_guessed_format()?.decode()?
            .resize_to_fill(Self::SIZE, Self::SIZE, FilterType::Triangle)
            .into_rgba8();
        let (width, height) = image.dimensions();
        // ARGB, in network byte order.
        let data = image.pixels().flat_map(|&Rgba([r, g, b, a])| [a, r, g, b]).collect();
        Ok(CoverIcon(Icon { width: width as i32, height: height as i32, data }))
    }
}

/// What the tray icon shows, which ksni reads.
struct Item {
    commands: Commands,
    requests: mpsc::UnboundedSender<TrayRequest>,
    playing: Playing,
    /// Without a cover, a placeholder is shown.
    cover: Option<CoverIcon>,
    window_shown: bool,
}

impl TrayIcon {
    /// Shows the tray icon, which controls `player` of the library at `root`, and sends what else
    /// it's asked to do to `requests`.
    pub async fn spawn(
        player: &Player,
        root: Arc<Path>,
        window_shown: watch::Receiver<bool>,
        requests: mpsc::UnboundedSender<TrayRequest>,
    ) -> Result<Self, ksni::Error> {
        let state = player.state();
        let (playing, cover) = {
            let state = state.borrow();
            (Playing::of(&state), Playing::cover(&state))
        };
        let item = Item {
            commands: player.commands().clone(),
            requests,
            playing,
            cover: CoverIcon::load(Arc::clone(&root), cover).await,
            window_shown: *window_shown.borrow(),
        };
        let handle = item.spawn().await?;
        Ok(TrayIcon { handle, root, state, window_shown })
    }

    /// Publishes changes until the player stops or whatever sends whether the window is shown does.
    pub async fn run(mut self) {
        let (mut playing, mut cover) = {
            let state = self.state.borrow_and_update();
            (Playing::of(&state), Playing::cover(&state))
        };
        loop {
            tokio::select! {
                changed = self.state.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let (now, now_cover) = {
                        let state = self.state.borrow_and_update();
                        (Playing::of(&state), Playing::cover(&state))
                    };
                    // The state changes far more often than what the icon shows of it.
                    if now != playing {
                        playing = now.clone();
                        self.handle.update(|item| item.playing = now).await;
                    }
                    // Read here rather than in a task of its own, so that covers are shown in order.
                    if now_cover != cover {
                        cover = now_cover.clone();
                        let icon = CoverIcon::load(Arc::clone(&self.root), now_cover).await;
                        self.handle.update(|item| item.cover = icon).await;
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

    /// A placeholder from the icon theme, without a cover. Panels prefer a name to a pixmap.
    fn icon_name(&self) -> String {
        match self.cover {
            Some(_) => String::new(),
            None => "multimedia-audio-player".to_owned(),
        }
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.cover.iter().map(|cover| cover.0.clone()).collect()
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

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::{CoverIcon, escape_markup};

    #[test]
    fn covers_are_cropped_to_a_square_in_argb() {
        let dir = tempfile::tempdir().unwrap();
        // Wider than it is tall, with the middle in one colour, so that it is what's left. Scaling
        // blends in the sides at the edges, so only the centre is checked.
        let path = dir.path().join("cover.jpg");
        let image = RgbaImage::from_fn(300, 100, |x, _| match x {
            100..200 => Rgba([10, 20, 30, 255]),
            _ => Rgba([255, 255, 255, 255]),
        });
        // Saved as a PNG, despite the name, as some covers are.
        image.save_with_format(&path, image::ImageFormat::Png).unwrap();

        let CoverIcon(icon) = CoverIcon::read(&path).unwrap();
        assert_eq!((icon.width, icon.height), (64, 64));
        assert_eq!(icon.data.len(), 64 * 64 * 4);
        let centre = (32 * 64 + 32) * 4;
        assert_eq!(icon.data[centre..centre + 4], [255, 10, 20, 30]);
    }

    #[test]
    fn markup_is_escaped() {
        assert_eq!(escape_markup("Simon & Garfunkel <live>"), "Simon &amp; Garfunkel &lt;live&gt;");
    }
}
