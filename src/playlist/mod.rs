//! Lists and Sets, kept as `.m3u` files in the library's data directory.

#[cfg(test)]
mod tests;

use std::{collections::HashSet, fmt::Debug, fs, hash::Hash, marker::PhantomData, mem, path::{Path, PathBuf}};

use derive_more::{Display, Error};
use diesel::QueryResult;

use crate::{library::{Database, Library, M3u}, model::{ArcStr, TrackPath}, storage::Error};

/// A kind of playlist, which decides where its files are and the order of its entries.
pub trait Kind: Debug + Clone + Copy + Hash + PartialEq + Eq {
    /// The directory of this kind's files, within the library's data directory.
    const DIR: &str;

    /// Puts entries in the order that they are kept in.
    fn arrange(entries: Vec<TrackPath>, library: &mut Database) -> QueryResult<Vec<TrackPath>>;
}

/// An ordered list of tracks, which can repeat.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum List {}

/// Tracks in library order, without repeats.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum Set {}

impl Kind for List {
    const DIR: &str = "lists";

    fn arrange(entries: Vec<TrackPath>, _: &mut Database) -> QueryResult<Vec<TrackPath>> {
        Ok(entries)
    }
}

impl Kind for Set {
    const DIR: &str = "sets";

    /// Library order, followed by any entries that aren't in the library, sorted by path.
    fn arrange(entries: Vec<TrackPath>, library: &mut Database) -> QueryResult<Vec<TrackPath>> {
        let tracks = library.tracks_at(&entries)?;
        let found: HashSet<&TrackPath> = tracks.iter().map(|track| track.path()).collect();
        let mut missing: Vec<TrackPath> = entries.into_iter()
            .filter(|path| !found.contains(path))
            .collect();
        missing.sort();
        missing.dedup();
        Ok(tracks.into_iter().map(|track| track.path().clone()).chain(missing).collect())
    }
}

/// A playlist's name, as shown in the interface. A single line, which isn't empty.
#[derive(Debug, Display, Clone, Hash, PartialEq, Eq)]
pub struct PlaylistName(ArcStr);

#[derive(Debug, Display, Error, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    #[display("a playlist's name can't be empty")]
    Empty,
    #[display("a playlist's name can't contain line breaks or other control characters")]
    Control,
}

impl PlaylistName {
    /// Trims the name, and refuses it if it can't be stored on one line.
    pub fn new(name: &str) -> Result<Self, NameError> {
        let name = name.trim();
        if name.is_empty() {
            Err(NameError::Empty)
        } else if name.chars().any(char::is_control) {
            Err(NameError::Control)
        } else {
            Ok(PlaylistName(name.into()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of a playlist's file, without its extension. It also names the playlist's image.
#[derive(Debug, Display, Clone, Hash, PartialEq, Eq)]
#[display("{stem}")]
pub struct PlaylistFile<K: Kind> {
    stem: ArcStr,
    kind: PhantomData<K>,
}

pub type ListFile = PlaylistFile<List>;
pub type SetFile = PlaylistFile<Set>;

impl<K: Kind> PlaylistFile<K> {
    /// Characters that are replaced by `_` in file names.
    const REPLACED: [char; 9] = ['*', ':', '<', '>', '?', '|', '"', '/', '.'];

    /// The file named after a playlist.
    pub fn for_name(name: &PlaylistName) -> Self {
        Self::new(name.as_str().replace(Self::REPLACED, "_").into())
    }

    /// A file name that was saved, such as in the queue. Returns `None` if no playlist could have it.
    pub fn from_stem(stem: &str) -> Option<Self> {
        (!stem.is_empty() && !stem.contains(Self::REPLACED)).then(|| Self::new(stem.into()))
    }

    fn new(stem: ArcStr) -> Self {
        PlaylistFile { stem, kind: PhantomData }
    }

    pub fn as_str(&self) -> &str {
        &self.stem
    }

    /// The name of a playlist that doesn't have a usable one of its own.
    pub fn fallback_name(&self) -> PlaylistName {
        PlaylistName(self.stem.clone())
    }

    /// The directory of this kind's files, within the library's data directory.
    pub fn dir(data_dir: &Path) -> PathBuf {
        data_dir.join(K::DIR)
    }

    pub fn path(&self, data_dir: &Path) -> PathBuf {
        Self::dir(data_dir).join(format!("{}.m3u", self.stem))
    }
}

/// The contents of a List or Set. Entries that aren't in the library are kept, so that they aren't
/// lost when the playlist is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist<K: Kind> {
    name: PlaylistName,
    entries: Vec<TrackPath>,
    kind: PhantomData<K>,
}

impl<K: Kind> Playlist<K> {
    pub fn new(name: PlaylistName, entries: Vec<TrackPath>) -> Self {
        Playlist { name, entries, kind: PhantomData }
    }

    /// Reads a playlist, with its entries arranged. If the file doesn't have a usable name, it is
    /// named after the file.
    pub fn read(file: &PlaylistFile<K>, library: &mut Library) -> Result<Self, Error> {
        let m3u = M3u::read(&file.path(library.data_dir()))?;
        let name = m3u.directive("PLAYLIST")
            .and_then(|name| PlaylistName::new(name).ok())
            .unwrap_or_else(|| file.fallback_name());
        let entries = K::arrange(m3u.entries().map(TrackPath::from).collect(), library)?;
        Ok(Self::new(name, entries))
    }

    /// Arranges the entries, then writes them to the file named after the playlist, replacing any
    /// that is already there.
    pub fn write(&mut self, library: &mut Library) -> Result<PlaylistFile<K>, Error> {
        self.entries = K::arrange(mem::take(&mut self.entries), library)?;
        let file = PlaylistFile::for_name(&self.name);
        let dir = PlaylistFile::<K>::dir(library.data_dir());
        fs::create_dir_all(&dir)?;

        let mut text = format!("#EXTM3U\n#PLAYLIST:{}\n", self.name);
        for entry in &self.entries {
            text.push_str(entry.as_str());
            text.push('\n');
        }
        // Written beside the file then moved over it, so that a failed write can't lose the old
        // contents. Stems never start with `.`, so this can't be another playlist.
        let temporary = dir.join(format!(".{file}.m3u.new"));
        fs::write(&temporary, text)?;
        fs::rename(&temporary, file.path(library.data_dir()))?;
        Ok(file)
    }

    pub fn name(&self) -> &PlaylistName {
        &self.name
    }

    pub fn entries(&self) -> &[TrackPath] {
        &self.entries
    }

    pub fn into_entries(self) -> Vec<TrackPath> {
        self.entries
    }
}
