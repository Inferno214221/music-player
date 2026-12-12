//! Android, through the Kotlin in `android/MainActivity.kt`. Android has no tray, so it has no
//! [`Tray`](super::Tray).

mod bridge;
mod media_session;

use std::{io, path::{Path, PathBuf}};

use super::{Files, Icons, Level, Notifier, Pickers};
use bridge::Pick;

pub use media_session::MediaSession;

/// Android's own pickers, through its storage framework. What they pick is turned into a path.
pub struct DocumentPickers;

impl Pickers for DocumentPickers {
    /// Only directories on the device's own storage or an SD card have paths.
    async fn pick_directory() -> Option<PathBuf> {
        bridge::pick(Pick::Directory).await
    }

    /// A copy in the app's cache, as an image picked may not be a file.
    async fn pick_image() -> Option<PathBuf> {
        bridge::pick(Pick::Image).await
    }
}

/// The app's own storage.
pub struct AppStorage;

impl Files for AppStorage {
    /// The app's own directory, which only it can read, and which is removed with it.
    fn data_home() -> Option<PathBuf> {
        bridge::data_dir().map(Path::to_path_buf)
    }

    /// Fails, as nothing opens a file on Android yet.
    fn open(_: &Path) -> io::Result<()> {
        Err(Unsupported::error())
    }
}

/// Does nothing, as there's nothing for it to do yet.
pub struct Unsupported;

impl Unsupported {
    fn error() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, "not supported on Android yet")
    }
}

/// Android's own notifications, with a channel for each level, so that each can be set apart.
pub struct AndroidNotifier;

impl Notifier for AndroidNotifier {
    type Error = String;

    /// Fails if notifications aren't allowed.
    async fn show(level: Level, summary: &str, body: Option<&str>) -> Result<(), String> {
        let level = match level {
            Level::Info => 0,
            Level::Warning => 1,
            Level::Error => 2,
        };
        bridge::notify(level, summary, body)
    }
}

impl Icons for Unsupported {
    /// None, so that the interface shows text in their place.
    fn find(_: &str) -> Option<PathBuf> {
        None
    }
}
