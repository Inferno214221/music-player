//! What the app needs of the system it runs on, such as media controls and notifications, as a trait
//! for each. Each platform's implementations are chosen at compile time, as the `System` types.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod linux;

use std::{fmt::Display, io, path::{Path, PathBuf}};

use tokio::sync::{mpsc, watch};

use crate::{artwork::{CoverCache, CoverSource}, player::Player};

#[cfg(target_os = "linux")]
pub type SystemMediaControls = linux::Mpris;
#[cfg(target_os = "linux")]
pub type SystemTray = linux::StatusNotifierTray;
#[cfg(target_os = "linux")]
pub type SystemNotifier = linux::FreedesktopNotifier;
#[cfg(target_os = "linux")]
pub type SystemIcons = linux::GtkIconTheme;
#[cfg(target_os = "linux")]
pub type SystemFiles = linux::Xdg;

#[cfg(target_os = "android")]
pub type SystemMediaControls = android::MediaSession;
#[cfg(target_os = "android")]
pub type SystemNotifier = android::AndroidNotifier;
#[cfg(target_os = "android")]
pub type SystemFiles = android::AppStorage;
#[cfg(target_os = "android")]
pub type SystemPickers = android::DocumentPickers;
/// Android's Back, which the app handles rather than closing.
#[cfg(target_os = "android")]
pub use android::back_presses;
/// Sends Rust's warnings, errors and panics to Android's log, which `adb logcat` shows, as Android
/// drops what's written to stdout and stderr.
#[cfg(target_os = "android")]
pub use android::install_logging;

/// Something asked of the app or its window. Playback is controlled without the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRequest {
    /// Shows the window if it's hidden, or hides it.
    ToggleWindow,
    /// Shows the window if it's hidden, and focuses it.
    RaiseWindow,
    Quit,
}

/// The system's media controls, such as media keys, for a player, whichever library it has open.
pub trait MediaControls: Sized {
    type Error: Display;

    /// Connects them, for `player`, with the cover that `cover_source` chooses, given through
    /// `covers`. What the controls ask of the app, other than playback, is sent to `requests`.
    fn connect(
        player: &Player,
        cover_source: watch::Receiver<CoverSource>,
        covers: CoverCache,
        requests: mpsc::UnboundedSender<AppRequest>,
    ) -> impl Future<Output = Result<Self, Self::Error>>;

    /// Publishes changes until the player stops, or whatever sends the choice of cover does.
    fn run(self) -> impl Future<Output = Result<(), Self::Error>>;
}

/// An icon in the system's tray, which lets the window be hidden while the player carries on.
pub trait Tray: Sized {
    type Error: Display;

    /// Shows it, controlling `player`, with the cover that `cover_source` chooses, and sends what
    /// else it's asked to do to `requests`.
    fn spawn(
        player: &Player,
        cover_source: watch::Receiver<CoverSource>,
        window_shown: watch::Receiver<bool>,
        requests: mpsc::UnboundedSender<AppRequest>,
    ) -> impl Future<Output = Result<Self, Self::Error>>;

    /// Publishes changes until the player stops, or whatever sends the choice of cover or whether
    /// the window is shown does.
    fn run(self) -> impl Future<Output = ()>;
}

/// How serious a notice is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Something that happened as asked, such as tracks being added to a playlist.
    Info,
    /// Something that was done, but not entirely as asked, such as a track that was skipped.
    Warning,
    /// Something that failed.
    Error,
}

/// Shows notices as the system's notifications.
pub trait Notifier {
    type Error: Display;

    /// Shows `summary`, with a `body` of plain text, with a line for each detail.
    fn show(level: Level, summary: &str, body: Option<&str>) -> impl Future<Output = Result<(), Self::Error>>;
}

/// The system's icons, by their freedesktop names. Only desktops have them, so the interface bundles
/// its own elsewhere.
#[cfg(desktop)]
pub trait Icons {
    /// The file of the icon called `name`, which must be an SVG. Only called on the UI thread.
    fn find(name: &str) -> Option<PathBuf>;
}

/// The system's own pickers, where the webview's can't give a path, as on Android, whose give
/// URIs. Desktops use the webview's.
pub trait Pickers {
    /// A directory, or none if the picker was cancelled or what was picked has no path.
    fn pick_directory() -> impl Future<Output = Option<PathBuf>>;

    /// An image, which may be a copy, kept only until the next is picked.
    fn pick_image() -> impl Future<Output = Option<PathBuf>>;
}

/// The system's places for files, and its applications for them.
pub trait Files {
    /// The directory that apps keep their own data in, which each app has a directory within.
    fn data_home() -> Option<PathBuf>;

    /// Opens a file in the system's default application for it, without waiting for it.
    fn open(path: &Path) -> io::Result<()>;
}
