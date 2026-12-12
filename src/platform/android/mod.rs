//! Android, through the Kotlin in `android/MainActivity.kt`. Android has no tray, so it has no
//! [`Tray`](super::Tray).

mod bridge;

use std::{convert::Infallible, io, path::{Path, PathBuf}};

use tokio::sync::{mpsc, watch};

use super::{AppRequest, Files, Icons, Level, MediaControls, Notifier};
use crate::{artwork::{CoverCache, CoverSource}, player::Player};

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

impl MediaControls for Unsupported {
    type Error = Infallible;

    async fn connect(
        _: &Player,
        _: watch::Receiver<CoverSource>,
        _: CoverCache,
        _: mpsc::UnboundedSender<AppRequest>,
    ) -> Result<Self, Infallible> {
        Ok(Unsupported)
    }

    async fn run(self) -> Result<(), Infallible> {
        Ok(())
    }
}

impl Notifier for Unsupported {
    type Error = io::Error;

    /// Fails, so that the notice is printed instead.
    async fn show(_: Level, _: &str, _: Option<&str>) -> io::Result<()> {
        Err(Self::error())
    }
}

impl Icons for Unsupported {
    /// None, so that the interface shows text in their place.
    fn find(_: &str) -> Option<PathBuf> {
        None
    }
}
