mod database;
mod m3u;
mod report;
mod scanner;
pub(crate) mod schema;
mod tags;

#[cfg(test)]
mod tests;

use std::{fs, io, path::{Path, PathBuf}};

use derive_more::{Deref, DerefMut, Display, Error, From};

use crate::model::PathToStrError;

pub use database::Database;
pub use report::{Problem, ScanReport};
pub use tags::{Field, IgnoredTag, TagError};

use scanner::Scan;

#[derive(Debug, Display, Error, From)]
pub enum Error {
    #[display("{_0}")]
    Io(io::Error),
    #[display("{_0}")]
    Connection(diesel::ConnectionError),
    #[display("{_0}")]
    Database(diesel::result::Error),
    #[display("{_0}")]
    Path(PathToStrError),
    #[display("the library's directory has no name")]
    NoName,
}

/// All the music in a directory, with the database built from it.
#[derive(Deref, DerefMut)]
pub struct Library {
    root: PathBuf,
    #[deref]
    #[deref_mut]
    database: Database,
}

impl Library {
    /// Opens the library at `root`, storing its files in a directory of the same name within
    /// `data_dir`. This doesn't scan it.
    pub fn open(root: impl Into<PathBuf>, data_dir: &Path) -> Result<Self, Error> {
        let root = root.into();
        let dir = data_dir.join(root.file_name().ok_or(Error::NoName)?);
        fs::create_dir_all(&dir)?;
        let database = Database::open(&dir.join("library.sqlite"))?;
        Ok(Library { root, database })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Rebuilds the database from the library's files. If the root can't be read, the database is
    /// left as it was.
    pub fn rescan(&mut self) -> Result<ScanReport, Error> {
        let scan = Scan::run(&self.root)?;
        self.database.replace(&scan)?;
        Ok(scan.into_report())
    }
}
