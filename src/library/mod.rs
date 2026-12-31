mod database;
mod m3u;
mod report;
mod scanner;
pub(crate) mod schema;
mod sort;
mod tags;

#[cfg(test)]
mod tests;

use std::{fs, io, path::{Path, PathBuf}};

use derive_more::{Deref, DerefMut};

use crate::{artwork::Thumbnails, history::History, playlist::{ImageRequest, ImageRequests, PlaylistFile}, query::{QueryConnection, QueryFile, Rows}, storage::Error};

pub use database::Database;
pub(crate) use m3u::M3u;
pub use report::{Problem, ProblemGroup, ScanReport, Subject};
pub use sort::{AlbumKey, ArtistKey, SortBy, SortKey, Sorting};
pub use tags::{Field, IgnoredTag, TagError};

use scanner::Scan;

/// All the music in a directory, with the database built from it.
#[derive(Deref, DerefMut)]
pub struct Library {
    root: PathBuf,
    data_dir: PathBuf,
    #[deref]
    #[deref_mut]
    database: Database,
    thumbnails: Thumbnails,
    /// Opened when a query is first run.
    queries: Option<QueryConnection>,
    /// Generated images for playlists and queries, asked for by edits and runs, which whoever holds
    /// the library makes once it's free.
    images: ImageRequests,
}

impl Library {
    /// The directory within a library's root that has its own files, so that they move with it.
    /// The scanner skips it, as it does every hidden directory.
    const DATA_DIR: &str = ".music-player";

    /// Opens the library at `root`, storing its own files in `.music-player` within it, which is
    /// created if required. The root itself must exist, as it's never created. This doesn't scan it.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, Error> {
        let root = root.into();
        let data_dir = root.join(Self::DATA_DIR);
        match fs::create_dir(&data_dir) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error.into()),
            _ => {},
        }
        let database = Database::open(&Self::database_path(&data_dir))?;
        let thumbnails = Thumbnails::new(root.as_path().into(), &data_dir);
        Ok(Library { root, data_dir, database, thumbnails, queries: None, images: ImageRequests::default() })
    }

    /// Asks for a playlist's or query's generated image, replacing any earlier request for it.
    pub(crate) fn request_image(&mut self, request: ImageRequest) {
        self.images.push(request);
    }

    /// Takes the generated images that have been asked for, to make them once the library is free.
    pub fn take_image_requests(&mut self) -> ImageRequests {
        std::mem::take(&mut self.images)
    }

    /// Deletes the files of the library at `root`, which is its `.music-player` directory, leaving
    /// everything else. A library without one is left as it is.
    pub fn delete_data(root: &Path) -> io::Result<()> {
        match fs::remove_dir_all(root.join(Self::DATA_DIR)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn database_path(data_dir: &Path) -> PathBuf {
        data_dir.join("library.sqlite")
    }

    /// The directory of this library's own files, `.music-player` within its root. Only the app
    /// changes it.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The thumbnails of the library's images, in its data directory.
    pub fn thumbnails(&self) -> &Thumbnails {
        &self.thumbnails
    }

    /// Rebuilds the database from the library's files and playlists, removes stale thumbnails, and
    /// asks for the generated images of playlists and queries, which are only made again if their
    /// covers have changed. If the root can't be read, the database is left as it was.
    pub fn rescan(&mut self) -> Result<ScanReport, Error> {
        let scan = Scan::run(&self.root)?;
        self.database.replace(&scan)?;
        // The library can be used without the rest, so the scan goes on if any of it fails.
        if let Err(error) = self.thumbnails.remove_stale() {
            eprintln!("can't remove stale thumbnails: {error}");
        }
        // Before the queries, which can read the playlists.
        if let Err(error) = PlaylistFile::refresh_all(self) {
            eprintln!("can't list the playlists: {error}");
        }
        if let Err(error) = QueryFile::refresh_images(self) {
            eprintln!("can't list the queries for their images: {error}");
        }
        Ok(scan.into_report())
    }

    /// Makes the library's history readable in queries, as `history.history`, without allowing
    /// changes to it. Sorting by recent plays needs it.
    pub fn attach_history(&mut self) -> Result<(), Error> {
        let path = History::path(&self.data_dir);
        self.database.attach_history(&path)
    }

    /// Runs the first statement of a query, which can only read the library and history, through
    /// a connection of its own.
    pub fn run_query(&mut self, sql: &str) -> Result<Rows, Error> {
        let queries = match &mut self.queries {
            Some(queries) => queries,
            None => {
                // Created if it doesn't exist yet, so that it can be attached.
                History::open(&self.data_dir)?;
                let queries = QueryConnection::open(
                    &Self::database_path(&self.data_dir),
                    &History::path(&self.data_dir),
                )?;
                self.queries.insert(queries)
            },
        };
        Ok(queries.run(sql)?)
    }
}
