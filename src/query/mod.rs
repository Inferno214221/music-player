//! Saved SQL queries, which read the library and history to choose what to queue.

mod connection;

#[cfg(test)]
mod tests;

use std::{fs, io::{self, Write}, path::{Path, PathBuf}, sync::Arc};

use derive_more::{Display, Error};
use diesel::{OptionalExtension, QueryResult};
use image::ImageResult;

use crate::{
    artwork::CoverGrid,
    library::Library,
    model::{AlbumDir, ArtistDir, TrackPath},
    playlist::{ImageBeside, ImageRequest, NameOwner, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName, album_covers},
    queue::{Enqueue, PlayReader, Resolved, Warning},
    storage,
};

pub(crate) use connection::QueryConnection;

/// The name of a query's file, without `.sql`, which is also the query's name.
#[derive(Debug, Display, Clone, Hash, PartialEq, Eq)]
pub struct QueryFile(Arc<str>);

impl QueryFile {
    /// Characters that are replaced by `_` in file names, as in playlists'.
    const REPLACED: [char; 9] = ['*', ':', '<', '>', '?', '|', '"', '/', '.'];

    /// The directory of every query's file, within the library's data directory.
    const DIR: &str = "queries";

    /// What a new query starts with: every track, in library order.
    const EXAMPLE: &str = include_str!("example.sql");

    /// The file named after a query, which is also its name.
    pub fn for_name(name: &PlaylistName) -> Self {
        QueryFile(name.as_str().replace(Self::REPLACED, "_").into())
    }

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

    /// Replaces the query's SQL. It is written beside the file then moved over it, so that a failed
    /// write can't lose the old SQL.
    pub fn write(&self, data_dir: &Path, sql: &str) -> io::Result<()> {
        // Stems never start with `.`, so this can't be another query.
        let temporary = Self::dir(data_dir).join(format!(".{self}.sql.new"));
        fs::write(&temporary, sql)?;
        fs::rename(&temporary, self.path(data_dir))
    }

    /// [`NameOwner::Query`] if a query, other than `except`, has a file name matching `stem`
    /// ignoring case.
    pub(crate) fn matching(data_dir: &Path, stem: &str, except: Option<&Self>) -> io::Result<Option<NameOwner>> {
        let lower = stem.to_lowercase();
        let taken = Self::all(data_dir)?.into_iter()
            .any(|file| Some(&file) != except && file.0.to_lowercase() == lower);
        Ok(taken.then_some(NameOwner::Query))
    }

    /// Refuses this file name if another query's or a playlist's matches it ignoring case, other
    /// than `except`, which is being renamed.
    fn check_free(&self, data_dir: &Path, except: Option<&Self>) -> Result<(), PlaylistError> {
        let owner = match Self::matching(data_dir, &self.0, except)? {
            Some(owner) => Some(owner),
            None => PlaylistFile::matching(data_dir, &self.0, None)?,
        };
        match owner {
            Some(owner) => Err(PlaylistError::Taken(owner)),
            None => Ok(()),
        }
    }

    /// Creates a query that lists every track, as an example, unless its name is taken.
    pub fn create(name: &PlaylistName, data_dir: &Path) -> Result<Self, PlaylistError> {
        let file = Self::for_name(name);
        file.check_free(data_dir, None)?;
        fs::create_dir_all(Self::dir(data_dir))?;
        // Never replaces a file, even one that appeared since it was checked.
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file.path(data_dir))?
            .write_all(Self::EXAMPLE.as_bytes())?;
        Ok(file)
    }

    /// Gives the query a new name, which also names its file and image.
    pub fn rename(&self, name: &PlaylistName, data_dir: &Path) -> Result<Self, PlaylistError> {
        let renamed = Self::for_name(name);
        renamed.check_free(data_dir, Some(self))?;
        // A change of case alone works, as the file is moved directly.
        if renamed != *self {
            self.image_beside(data_dir).rename(renamed.as_str())?;
            fs::rename(self.path(data_dir), renamed.path(data_dir))?;
        }
        Ok(renamed)
    }

    /// Replaces the query with a List or Set of the tracks that queueing it would yield, which keeps
    /// its name and image. The query's file is deleted, permanently. If it can't be run, or anything
    /// else fails before then, it's left as it was.
    pub fn convert(&self, kind: PlaylistKind, library: &mut Library) -> Result<PlaylistFile, PlaylistError> {
        let sql = self.read(library.data_dir())?;
        let resolved = library.run_query(&sql)?.resolve(library)?;
        // Only a file that was written by hand could have its name.
        if let Some(owner) = PlaylistFile::matching(library.data_dir(), self.as_str(), None)? {
            return Err(PlaylistError::Taken(owner));
        }
        let entries = resolved.tracks.iter().map(|track| track.path().clone()).collect();
        let playlist = kind.write(PlaylistName::from(self), entries, library)?;

        if let Err(error) = fs::remove_file(self.path(library.data_dir())) {
            // Otherwise, both would have the name.
            playlist.delete(library)?;
            return Err(error.into());
        }
        // Too late to go back, but nothing else depends on the image.
        if let Err(error) = playlist.take_images(&self.image_beside(library.data_dir()), library) {
            eprintln!("can't move the image of {self}: {error}");
        }
        Ok(playlist)
    }

    /// Removes the query's file and images, permanently.
    pub fn delete(&self, data_dir: &Path) -> io::Result<()> {
        self.image_beside(data_dir).remove_all()?;
        fs::remove_file(self.path(data_dir))
    }

    fn image_beside(&self, data_dir: &Path) -> ImageBeside<'_> {
        ImageBeside::new(Self::dir(data_dir), self.as_str())
    }

    /// The query's image, if it has one.
    pub fn image(&self, data_dir: &Path) -> Option<PathBuf> {
        self.image_beside(data_dir).find()
    }

    /// Copies an image next to the query's file, replacing any that it had.
    pub fn set_image(&self, data_dir: &Path, source: &Path) -> Result<PathBuf, PlaylistError> {
        self.image_beside(data_dir).set(source)
    }

    /// Removes the query's image, running it to ask for one generated from its results in its
    /// place. If it can't be run, that is reported, and there is none.
    pub fn remove_image(&self, library: &mut Library) -> io::Result<()> {
        self.image_beside(library.data_dir()).remove()?;
        self.refresh_image(library);
        Ok(())
    }

    /// Asks for the generated image of every query without a chosen one, in case their results or
    /// covers have changed, such as after a scan. That runs each of them.
    pub(crate) fn refresh_images(library: &mut Library) -> io::Result<()> {
        for file in Self::all(library.data_dir())? {
            if file.image(library.data_dir()).is_none() {
                file.refresh_image(library);
            }
        }
        Ok(())
    }

    /// Runs the query to ask for its generated image. If it can't be run, that is reported, and
    /// none is.
    fn refresh_image(&self, library: &mut Library) {
        if let Err(error) = self.run(library) {
            eprintln!("can't run {self} for its image: {error}");
        }
    }

    /// The image generated from the query's covers or mugs, if it has one.
    pub fn generated_image(&self, data_dir: &Path) -> Option<PathBuf> {
        self.image_beside(data_dir).generated()
    }

    /// Makes the image generated from `grid`, within the library at `root`, unless it's unchanged
    /// or the query has an image of its own. Returns whether it changed.
    pub fn generate_image(&self, data_dir: &Path, grid: &CoverGrid, root: &Path) -> ImageResult<bool> {
        self.image_beside(data_dir).generate(grid, root)
    }

    /// Reads and runs the query.
    pub fn run(&self, library: &mut Library) -> Result<Rows, storage::Error> {
        let sql = self.read(library.data_dir())?;
        self.run_sql(&sql, library)
    }

    /// Runs `sql`, which was read from the query's file, then asks for the query's generated image
    /// from its rows. If their covers can't be read, it is reported, and none is.
    pub fn run_sql(&self, sql: &str, library: &mut Library) -> Result<Rows, storage::Error> {
        let rows = library.run_query(sql)?;
        match rows.covers(library) {
            Ok(grid) => library.request_image(ImageRequest::new(self.path(library.data_dir()), self.0.clone(), grid)),
            Err(error) => eprintln!("can't read the covers of {self}: {error}"),
        }
        Ok(rows)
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

    /// The images of the first four distinct rows that have one: the covers of tracks' albums and
    /// of albums, or artists' mugs. Rows that aren't in the library are skipped.
    fn covers(&self, library: &mut Library) -> QueryResult<CoverGrid> {
        let mut grid = CoverGrid::default();
        match self {
            Rows::Empty => {},
            Rows::Tracks(paths) => grid = album_covers(paths, library)?,
            Rows::Albums(dirs) => {
                for dir in dirs {
                    if grid.is_full() {
                        break;
                    }
                    if let Some(album) = library.album(dir).optional()?
                        && let Some(cover) = album.cover()
                    {
                        grid.add(cover);
                    }
                }
            },
            Rows::Artists(dirs) => {
                for dir in dirs {
                    if grid.is_full() {
                        break;
                    }
                    if let Some(artist) = library.artist(dir).optional()?
                        && let Some(mug) = artist.mug()
                    {
                        grid.add(mug);
                    }
                }
            },
        }
        Ok(grid)
    }

    /// Adds the tracks that an album or artist would queue.
    fn add(resolved: &mut Resolved, item: Enqueue, library: &mut Library) -> Result<(), storage::Error> {
        resolved.tracks.extend(item.resolve(library)?.tracks);
        Ok(())
    }
}
