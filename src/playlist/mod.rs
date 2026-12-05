//! Lists and Sets, kept together as `.m3u` files in the library's data directory. A Set's file says
//! that it is one, with `#PLAYLISTTYPE:Set`. Any other file is a List.

#[cfg(test)]
mod tests;

use std::{collections::HashSet, fmt::Debug, fs, io, marker::PhantomData, mem, path::{Path, PathBuf}};

use derive_more::{Display, Error};
use diesel::QueryResult;

use crate::{library::{Database, Library, M3u}, model::{ArcStr, TrackPath}, queue::{PlayReader, Resolved, Warning}, storage::Error};

/// Whether a playlist is a List or a Set, when that is only known once its file is read.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum PlaylistKind {
    List,
    Set,
}

impl PlaylistKind {
    /// The extended M3U directive that says what kind a playlist is.
    const DIRECTIVE: &str = "PLAYLISTTYPE";

    /// The directive's value for this kind. Lists don't have one.
    const fn directive(self) -> Option<&'static str> {
        match self {
            PlaylistKind::List => None,
            PlaylistKind::Set => Some("Set"),
        }
    }

    /// The kind that a file says it is, ignoring the case of ASCII letters. Without the directive,
    /// it is a List. With a value that isn't recognised, it is also a List, and the value is
    /// returned too.
    fn of(m3u: &M3u) -> (Self, Option<&str>) {
        match m3u.directive(Self::DIRECTIVE).map(str::trim) {
            None => (PlaylistKind::List, None),
            Some(value) if value.eq_ignore_ascii_case("list") => (PlaylistKind::List, None),
            Some(value) if value.eq_ignore_ascii_case("set") => (PlaylistKind::Set, None),
            Some(value) => (PlaylistKind::List, Some(value)),
        }
    }
}

/// A playlist whose `#PLAYLISTTYPE` isn't recognised, so it is read as a List.
#[derive(Debug, Display, Clone, PartialEq, Eq)]
#[display("the type of the playlist {file}, {value}, isn't recognised, so it is read as a List")]
pub struct UnknownType {
    pub file: PlaylistFile,
    pub value: ArcStr,
}

/// A kind of playlist, which decides the order of its entries.
pub trait Kind: Debug + Clone + Copy + PartialEq + Eq {
    const KIND: PlaylistKind;

    /// Puts entries in the order that they are kept in.
    fn arrange(entries: Vec<TrackPath>, library: &mut Database) -> QueryResult<Vec<TrackPath>>;
}

/// An ordered list of tracks, which can repeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {}

/// Tracks in library order, without repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {}

impl Kind for List {
    const KIND: PlaylistKind = PlaylistKind::List;

    fn arrange(entries: Vec<TrackPath>, _: &mut Database) -> QueryResult<Vec<TrackPath>> {
        Ok(entries)
    }
}

impl Kind for Set {
    const KIND: PlaylistKind = PlaylistKind::Set;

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

/// The name of a playlist's file, without its extension. It also names the playlist's image. Lists
/// and Sets are in the same directory, so they can't share a name.
#[derive(Debug, Display, Clone, Hash, PartialEq, Eq)]
pub struct PlaylistFile(ArcStr);

/// A playlist, as it is listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub file: PlaylistFile,
    pub name: PlaylistName,
    pub kind: PlaylistKind,
}

impl PlaylistFile {
    /// Characters that are replaced by `_` in file names.
    const REPLACED: [char; 9] = ['*', ':', '<', '>', '?', '|', '"', '/', '.'];

    /// The directory of every playlist's file, within the library's data directory.
    const DIR: &str = "playlists";

    /// The file named after a playlist.
    pub fn for_name(name: &PlaylistName) -> Self {
        PlaylistFile(name.as_str().replace(Self::REPLACED, "_").into())
    }

    /// A file name that was saved, such as in the queue. Returns `None` if no playlist could have it.
    pub fn from_stem(stem: &str) -> Option<Self> {
        (!stem.is_empty() && !stem.contains(Self::REPLACED)).then(|| PlaylistFile(stem.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name of a playlist that doesn't have a usable one of its own.
    pub fn fallback_name(&self) -> PlaylistName {
        PlaylistName(self.0.clone())
    }

    /// The name in the playlist's file, or the fallback if it doesn't have a usable one.
    fn name_in(&self, m3u: &M3u) -> PlaylistName {
        m3u.directive("PLAYLIST")
            .and_then(|name| PlaylistName::new(name).ok())
            .unwrap_or_else(|| self.fallback_name())
    }

    /// The directory of every playlist's file.
    pub fn dir(data_dir: &Path) -> PathBuf {
        data_dir.join(Self::DIR)
    }

    pub fn path(&self, data_dir: &Path) -> PathBuf {
        Self::dir(data_dir).join(format!("{self}.m3u"))
    }

    /// Reads the playlist, as whichever kind its file says it is, with its entries arranged. If the
    /// file doesn't have a usable name, it is named after the file. If its type isn't recognised,
    /// that is returned too.
    pub fn read(&self, library: &mut Library) -> Result<(AnyPlaylist, Option<UnknownType>), Error> {
        let m3u = M3u::read(&self.path(library.data_dir()))?;
        let (kind, unknown) = PlaylistKind::of(&m3u);
        let unknown = unknown.map(|value| UnknownType { file: self.clone(), value: value.into() });
        let playlist = match kind {
            PlaylistKind::List => AnyPlaylist::List(Playlist::from_m3u(self, &m3u, library)?),
            PlaylistKind::Set => AnyPlaylist::Set(Playlist::from_m3u(self, &m3u, library)?),
        };
        Ok((playlist, unknown))
    }

    /// Reads only the playlist's name and kind. A file that can't be read is listed as a List
    /// named after the file, so that opening it shows why. So is one with a type that isn't
    /// recognised, which is only reported when it is opened or queued.
    fn list(self, data_dir: &Path) -> Listed {
        match M3u::read(&self.path(data_dir)) {
            Ok(m3u) => Listed { name: self.name_in(&m3u), kind: PlaylistKind::of(&m3u).0, file: self },
            Err(_) => Listed { name: self.fallback_name(), kind: PlaylistKind::List, file: self },
        }
    }

    /// Every playlist, by name, ignoring the case of ASCII letters, then by file name. Other files
    /// are ignored.
    pub fn all(data_dir: &Path) -> io::Result<Vec<Listed>> {
        let entries = match fs::read_dir(Self::dir(data_dir)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut listed = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "m3u")
                && let Some(file) = path.file_stem().and_then(|stem| stem.to_str()).and_then(Self::from_stem)
            {
                listed.push(file.list(data_dir));
            }
        }
        listed.sort_by_cached_key(|Listed { file, name, .. }| {
            (name.as_str().to_ascii_lowercase(), file.as_str().to_owned())
        });
        Ok(listed)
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

    fn from_m3u(file: &PlaylistFile, m3u: &M3u, library: &mut Database) -> QueryResult<Self> {
        let entries = K::arrange(m3u.entries().map(TrackPath::from).collect(), library)?;
        Ok(Self::new(file.name_in(m3u), entries))
    }

    /// Reads the tracks of the entries, leaving out those that aren't in the library.
    pub fn resolve(&self, library: &mut Database) -> QueryResult<Resolved> {
        let mut reader = PlayReader::new(library);
        let mut resolved = Resolved::default();
        for path in &self.entries {
            match reader.find(path)? {
                Some(track) => resolved.tracks.push(track),
                None => resolved.warnings.push(Warning::Missing(path.clone())),
            }
        }
        Ok(resolved)
    }

    /// Arranges the entries, then writes them to the file named after the playlist, replacing any
    /// playlist of either kind that is already there.
    pub fn write(&mut self, library: &mut Library) -> Result<PlaylistFile, Error> {
        self.entries = K::arrange(mem::take(&mut self.entries), library)?;
        let file = PlaylistFile::for_name(&self.name);
        let dir = PlaylistFile::dir(library.data_dir());
        fs::create_dir_all(&dir)?;

        let mut text = format!("#EXTM3U\n#PLAYLIST:{}\n", self.name);
        if let Some(kind) = K::KIND.directive() {
            text.push_str(&format!("#{}:{kind}\n", PlaylistKind::DIRECTIVE));
        }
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
}

/// A List or Set, whichever its file says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnyPlaylist {
    List(Playlist<List>),
    Set(Playlist<Set>),
}

impl AnyPlaylist {
    pub fn kind(&self) -> PlaylistKind {
        match self {
            AnyPlaylist::List(_) => PlaylistKind::List,
            AnyPlaylist::Set(_) => PlaylistKind::Set,
        }
    }

    pub fn name(&self) -> &PlaylistName {
        match self {
            AnyPlaylist::List(playlist) => playlist.name(),
            AnyPlaylist::Set(playlist) => playlist.name(),
        }
    }

    pub fn resolve(&self, library: &mut Database) -> QueryResult<Resolved> {
        match self {
            AnyPlaylist::List(playlist) => playlist.resolve(library),
            AnyPlaylist::Set(playlist) => playlist.resolve(library),
        }
    }
}
