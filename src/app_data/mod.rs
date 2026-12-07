//! The app's own files, which are shared between libraries.

mod libraries;
mod schema;
mod settings;

use std::{env, fs, path::{Path, PathBuf}};

use diesel::SqliteConnection;
use diesel_migrations::{EmbeddedMigrations, embed_migrations};

use crate::storage::{self, Error};

pub use libraries::{KnownLibrary, Libraries};
pub use settings::Settings;

/// The app's own directory, shared between libraries. It has `app.sqlite`, with the known
/// libraries, the settings and the volume, and the covers given to MPRIS.
#[derive(Debug, Clone)]
pub struct AppDir(PathBuf);

impl AppDir {
    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/app");

    /// `$XDG_DATA_HOME/music-player`, or `~/.local/share/music-player` without it, created if
    /// required.
    pub fn locate() -> Result<Self, Error> {
        let data_home = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            // The specification says to ignore relative paths.
            .filter(|path| path.is_absolute())
            .or_else(|| env::home_dir().map(|home| home.join(".local/share")))
            .ok_or(Error::NoDataHome)?;
        Self::new(data_home.join("music-player"))
    }

    /// The directory at `path`, created if required.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, Error> {
        let path = path.into();
        fs::create_dir_all(&path)?;
        Ok(AppDir(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Connects to `app.sqlite`, creating it or running its migrations if required.
    fn connect(&self) -> Result<SqliteConnection, Error> {
        storage::connect_migrated(&self.0.join("app.sqlite"), Self::MIGRATIONS)
    }
}
