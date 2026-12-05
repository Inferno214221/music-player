//! Saved SQL queries, which read the library and history to choose what to queue.

mod connection;

#[cfg(test)]
mod tests;

use std::{fs, io, path::{Path, PathBuf}};

use derive_more::{Display, Error};
use diesel::OptionalExtension;

use crate::{
    library::Library,
    model::{AlbumDir, ArcStr, ArtistDir, TrackPath},
    queue::{Enqueue, PlayReader, Resolved, Warning},
    storage,
};

pub(crate) use connection::QueryConnection;

/// The name of a query's file, without `.sql`, which is also the query's name.
#[derive(Debug, Display, Clone, Hash, PartialEq, Eq)]
pub struct QueryFile(ArcStr);

impl QueryFile {
    /// Characters that are replaced by `_` in file names, as in playlists'.
    const REPLACED: [char; 9] = ['*', ':', '<', '>', '?', '|', '"', '/', '.'];

    /// The directory of every query's file, within the library's data directory.
    const DIR: &str = "queries";

    /// A file name that was saved, such as in the queue. Returns `None` if no query could have it.
    pub fn from_stem(stem: &str) -> Option<Self> {
        (!stem.is_empty() && !stem.contains(Self::REPLACED)).then(|| QueryFile(stem.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The directory of every query's file.
    pub fn dir(data_dir: &Path) -> PathBuf {
        data_dir.join(Self::DIR)
    }

    pub fn path(&self, data_dir: &Path) -> PathBuf {
        Self::dir(data_dir).join(format!("{self}.sql"))
    }

    /// Every query, by name, ignoring the case of ASCII letters. Other files are ignored, and
    /// without the directory, there are none.
    pub fn all(data_dir: &Path) -> io::Result<Vec<Self>> {
        let entries = match fs::read_dir(Self::dir(data_dir)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut files = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "sql")
                && let Some(file) = path.file_stem().and_then(|stem| stem.to_str()).and_then(Self::from_stem)
            {
                files.push(file);
            }
        }
        files.sort_by_cached_key(|file| (file.as_str().to_ascii_lowercase(), file.as_str().to_owned()));
        Ok(files)
    }

    /// The query's SQL, as it is saved.
    pub fn read(&self, data_dir: &Path) -> io::Result<String> {
        fs::read_to_string(self.path(data_dir))
    }

    /// Reads and runs the query.
    pub fn run(&self, library: &mut Library) -> Result<Rows, storage::Error> {
        let sql = self.read(library.data_dir())?;
        library.run_query(&sql)
    }
}

/// Why a query's rows couldn't be used.
#[derive(Debug, Display, Error)]
pub enum QueryError {
    #[display("the query failed: {_0}")]
    Sql(diesel::result::Error),
    #[display("the query has no track_path, album_dir or artist_dir column")]
    NoIdentifier,
    #[display("row {row} of the query has no {column}")]
    NullIdentifier { column: &'static str, row: usize },
}

/// A query's rows, which are all the same type, in their order and with any repeats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rows {
    /// A query without rows, which has no type.
    Empty,
    Tracks(Vec<TrackPath>),
    Albums(Vec<AlbumDir>),
    Artists(Vec<ArtistDir>),
}

impl Rows {
    /// The identifying columns, from the smallest item to the largest. A row's type is the first
    /// of these that the query has.
    const IDENTIFIERS: [&str; 3] = ["track_path", "album_dir", "artist_dir"];

    /// The tracks of every row, in order. Rows that aren't in the library are left out, with a
    /// warning for each.
    pub fn resolve(&self, library: &mut Library) -> Result<Resolved, storage::Error> {
        let mut resolved = Resolved::default();
        match self {
            Rows::Empty => (),
            Rows::Tracks(paths) => {
                let mut reader = PlayReader::new(library);
                for path in paths {
                    match reader.find(path)? {
                        Some(track) => resolved.tracks.push(track),
                        None => resolved.warnings.push(Warning::Missing(path.clone())),
                    }
                }
            },
            Rows::Albums(dirs) => {
                for dir in dirs {
                    match library.album(dir).optional()? {
                        Some(_) => Self::add(&mut resolved, Enqueue::Album(dir.clone()), library)?,
                        None => resolved.warnings.push(Warning::MissingAlbum(dir.clone())),
                    }
                }
            },
            Rows::Artists(dirs) => {
                for dir in dirs {
                    match library.artist(dir).optional()? {
                        Some(_) => Self::add(&mut resolved, Enqueue::Artist(dir.clone()), library)?,
                        None => resolved.warnings.push(Warning::MissingArtist(dir.clone())),
                    }
                }
            },
        }
        Ok(resolved)
    }

    /// Adds the tracks that an album or artist would queue.
    fn add(resolved: &mut Resolved, item: Enqueue, library: &mut Library) -> Result<(), storage::Error> {
        resolved.tracks.extend(item.resolve(library)?.tracks);
        Ok(())
    }
}
