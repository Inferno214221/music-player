//! Lists and Sets, kept together as `.m3u` files in the library's data directory. A Set's file says
//! that it is one, with `#PLAYLISTTYPE:Set`. Any other file is a List.

mod image;

#[cfg(test)]
mod tests;

use std::{collections::{HashMap, HashSet}, fmt::Debug, fs, io, marker::PhantomData, mem, path::{Path, PathBuf}, sync::Arc};

use ::image::ImageResult;
use derive_more::{Display, Error};
use diesel::{OptionalExtension, QueryResult};

use crate::{artwork::CoverGrid, library::{Database, Library, M3u},model::{AlbumDir, ArcStr, ArtistDir, Track, TrackPath}, query::QueryFile, queue::{Play, PlayReader, Resolved, Warning}, storage::Error};

pub(crate) use image::ImageBeside;
pub use image::{ImageRequest, ImageRequests};

/// Whether a playlist is a List or a Set, when that is only known once its file is read.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum PlaylistKind {
    List,
    Set,
}

impl PlaylistKind {
    /// Every kind, in the order shown.
    pub const ALL: [PlaylistKind; 2] = [PlaylistKind::List, PlaylistKind::Set];

    /// The extended M3U directive that says what kind a playlist is.
    const DIRECTIVE: &str = "PLAYLISTTYPE";

    /// The directive's value for this kind. Lists don't have one.
    const fn directive(self) -> Option<&'static str> {
        match self {
            PlaylistKind::List => None,
            PlaylistKind::Set => Some("Set"),
        }
    }

    /// Creates an empty playlist of this kind, unless its name is taken.
    pub fn create(self, name: PlaylistName, library: &mut Library) -> Result<PlaylistFile, PlaylistError> {
        match self {
            PlaylistKind::List => Playlist::<List>::create(name, library),
            PlaylistKind::Set => Playlist::<Set>::create(name, library),
        }
    }

    /// Writes a playlist of this kind to the file named after it, replacing any that is there.
    pub(crate) fn write(
        self,
        name: PlaylistName,
        entries: Vec<TrackPath>,
        library: &mut Library,
    ) -> Result<PlaylistFile, Error> {
        match self {
            PlaylistKind::List => Playlist::<List>::new(name, entries).write(library),
            PlaylistKind::Set => Playlist::<Set>::new(name, entries).write(library),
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
    #[display("a name can't be empty")]
    Empty,
    #[display("a name can't contain line breaks or other control characters")]
    Control,
}

/// The type of item whose file name matches a name being given, ignoring case.
#[derive(Debug, Display, Clone, Copy, PartialEq, Eq)]
pub enum NameOwner {
    #[display("a List")]
    List,
    #[display("a Set")]
    Set,
    #[display("a query")]
    Query,
}

impl From<PlaylistKind> for NameOwner {
    fn from(kind: PlaylistKind) -> Self {
        match kind {
            PlaylistKind::List => NameOwner::List,
            PlaylistKind::Set => NameOwner::Set,
        }
    }
}

/// Why a playlist couldn't be created or changed.
#[derive(Debug, Display, Error)]
pub enum PlaylistError {
    /// Another playlist's or query's file name matches, ignoring case.
    #[display("that name is taken by {_0}")]
    Taken(#[error(not(source))] NameOwner),
    #[display("{} can't be used, because only JPEG, PNG, WebP and SVG images can", _0.display())]
    UnsupportedImage(#[error(not(source))] PathBuf),
    /// An entry isn't where it was when it was shown, because the file changed since.
    #[display("the playlist changed since it was shown, so it was left as it is")]
    Changed,
    #[display("a Set is always in library order, so it can't be reordered")]
    Unordered,
    #[display("{_0}")]
    Storage(Error),
}

impl From<Error> for PlaylistError {
    fn from(error: Error) -> Self {
        PlaylistError::Storage(error)
    }
}

impl From<io::Error> for PlaylistError {
    fn from(error: io::Error) -> Self {
        PlaylistError::Storage(error.into())
    }
}

impl From<diesel::result::Error> for PlaylistError {
    fn from(error: diesel::result::Error) -> Self {
        PlaylistError::Storage(error.into())
    }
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

/// A query's name, which is its file's, so it's always a usable file name too.
impl From<&QueryFile> for PlaylistName {
    fn from(query: &QueryFile) -> Self {
        PlaylistName(query.as_str().into())
    }
}

/// The name of a playlist's file, without its extension. It also names the playlist's image. Lists
/// and Sets are in the same directory, so they can't share a name.
#[derive(Debug, Display, Clone, Hash, PartialEq, Eq)]
pub struct PlaylistFile(ArcStr);

/// What adding tracks to a playlist did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// The playlist's name.
    pub name: PlaylistName,
    /// How many entries the playlist gained, which is fewer than were added if a Set already had
    /// some of them.
    pub count: usize,
}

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

    /// Every playlist, by name, ignoring the case of ASCII letters, then by file name.
    pub fn all(data_dir: &Path) -> io::Result<Vec<Listed>> {
        let mut listed: Vec<Listed> = Self::files(data_dir)?.into_iter()
            .map(|file| file.list(data_dir))
            .collect();
        listed.sort_by_cached_key(|Listed { file, name, .. }| {
            (name.as_str().to_ascii_lowercase(), file.as_str().to_owned())
        });
        Ok(listed)
    }

    /// Every playlist's file, in no particular order. Other files are ignored.
    fn files(data_dir: &Path) -> io::Result<Vec<Self>> {
        let entries = match fs::read_dir(Self::dir(data_dir)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut files = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "m3u")
                && let Some(file) = path.file_stem().and_then(|stem| stem.to_str()).and_then(Self::from_stem)
            {
                files.push(file);
            }
        }
        Ok(files)
    }

    /// Refuses this file name if another playlist's or a query's matches it ignoring case, other
    /// than `except`, which is being renamed.
    fn check_free(&self, data_dir: &Path, except: Option<&Self>) -> Result<(), PlaylistError> {
        let owner = match Self::matching(data_dir, &self.0, except)? {
            Some(owner) => Some(owner),
            None => QueryFile::matching(data_dir, &self.0, None)?,
        };
        match owner {
            Some(owner) => Err(PlaylistError::Taken(owner)),
            None => Ok(()),
        }
    }

    /// The kind of the playlist, other than `except`, whose file name matches `stem` ignoring case.
    pub(crate) fn matching(data_dir: &Path, stem: &str, except: Option<&Self>) -> io::Result<Option<NameOwner>> {
        let lower = stem.to_lowercase();
        let taken = Self::files(data_dir)?.into_iter()
            .find(|file| Some(file) != except && file.0.to_lowercase() == lower);
        Ok(taken.map(|file| file.list(data_dir).kind.into()))
    }

    /// Gives the playlist a new name, which also names its file and image. The file is rewritten.
    pub fn rename(&self, name: PlaylistName, library: &mut Library) -> Result<Self, PlaylistError> {
        let data_dir = library.data_dir();
        let renamed = Self::for_name(&name);
        renamed.check_free(data_dir, Some(self))?;
        let (playlist, _) = self.read(library)?;

        // Moved first, so that a change of case alone works on any file system.
        if renamed != *self {
            let data_dir = library.data_dir();
            self.image_beside(data_dir).rename(renamed.as_str())?;
            fs::rename(self.path(data_dir), renamed.path(data_dir))?;
        }
        let old_name = playlist.name().clone();
        let is_same = old_name == name;
        let file = match playlist {
            AnyPlaylist::List(mut list) => list.rename_and_write(name, library),
            AnyPlaylist::Set(mut set) => set.rename_and_write(name, library),
        }?;
        if !is_same {
            Self::forget_tracks(&old_name, library);
        }
        Ok(file)
    }

    /// Makes the playlist a List or a Set, keeping its name, file and image. As a Set, its entries
    /// lose their order and repeats, which making it a List again doesn't restore. The file is
    /// rewritten.
    pub fn convert(&self, kind: PlaylistKind, library: &mut Library) -> Result<(), PlaylistError> {
        let (playlist, _) = self.read(library)?;
        match kind {
            PlaylistKind::List => playlist.into_kind::<List>().edit_and_write(self, library, |_, _| Ok(())),
            PlaylistKind::Set => playlist.into_kind::<Set>().edit_and_write(self, library, |_, _| Ok(())),
        }?;
        Ok(())
    }

    /// Reads the playlist, changes its entries with `edit`, then arranges them and writes them back
    /// to this file, which may not be the one named after the playlist. Returns the playlist's
    /// name, what `edit` returned, and how many entries it has once arranged.
    fn edit<T>(
        &self,
        library: &mut Library,
        edit: impl FnOnce(PlaylistKind, &mut Vec<TrackPath>, &mut Database) -> Result<T, PlaylistError>,
    ) -> Result<(PlaylistName, T, usize), PlaylistError> {
        let (playlist, _) = self.read(library)?;
        match playlist {
            AnyPlaylist::List(list) => list.edit_and_write(self, library, |entries, library| {
                edit(PlaylistKind::List, entries, library)
            }),
            AnyPlaylist::Set(set) => set.edit_and_write(self, library, |entries, library| {
                edit(PlaylistKind::Set, entries, library)
            }),
        }
    }

    /// Adds tracks to the end of a List, or merges them into a Set. The file is rewritten.
    pub fn add(&self, tracks: Vec<TrackPath>, library: &mut Library) -> Result<Added, PlaylistError> {
        let (name, before, after) = self.edit(library, |_, entries, _| {
            let before = entries.len();
            entries.extend(tracks);
            Ok(before)
        })?;
        Ok(Added { name, count: after - before })
    }

    /// Adds tracks to a List before one of its entries, or merges them into a Set, whose order is
    /// its own, so that the entry doesn't matter. The file is rewritten.
    pub fn insert(
        &self,
        tracks: Vec<TrackPath>,
        next: &EntryRef,
        library: &mut Library,
    ) -> Result<Added, PlaylistError> {
        let (name, before, after) = self.edit(library, |kind, entries, _| {
            let before = entries.len();
            match kind {
                PlaylistKind::List => {
                    next.check(entries)?;
                    entries.splice(next.index..next.index, tracks);
                },
                PlaylistKind::Set => entries.extend(tracks),
            }
            Ok(before)
        })?;
        Ok(Added { name, count: after - before })
    }

    /// Moves a List's entry to take the place of another, which moves one place towards where it
    /// was. A Set can't be reordered.
    pub fn move_entry(
        &self,
        from: &EntryRef,
        to: &EntryRef,
        library: &mut Library,
    ) -> Result<(), PlaylistError> {
        self.edit(library, |kind, entries, _| {
            if kind == PlaylistKind::Set {
                return Err(PlaylistError::Unordered);
            }
            from.check(entries)?;
            to.check(entries)?;
            let entry = entries.remove(from.index);
            entries.insert(to.index, entry);
            Ok(())
        })?;
        Ok(())
    }

    /// Removes entries, returning how many there were. Other entries, including missing ones,
    /// keep their order.
    pub fn remove(&self, removal: &Removal, library: &mut Library) -> Result<usize, PlaylistError> {
        let (_, removed, _) = self.edit(library, |_, entries, library| {
            let before = entries.len();
            match removal {
                Removal::Entry(entry) => {
                    entry.check(entries)?;
                    entries.remove(entry.index);
                },
                Removal::Album(dir) => retain_by_track(entries, library, |track| {
                    track.is_none_or(|track| track.album_dir() != dir)
                })?,
                Removal::Artist(dir) => retain_by_track(entries, library, |track| {
                    track.is_none_or(|track| track.artist_dir() != dir)
                })?,
                Removal::Missing => retain_by_track(entries, library, |track| track.is_some())?,
            }
            Ok(before - entries.len())
        })?;
        Ok(removed)
    }

    /// Removes the playlist's file and images, permanently.
    pub fn delete(&self, library: &mut Library) -> io::Result<()> {
        let data_dir = library.data_dir();
        let Listed { name, .. } = self.clone().list(data_dir);
        self.image_beside(data_dir).remove_all()?;
        fs::remove_file(self.path(data_dir))?;
        Self::forget_tracks(&name, library);
        Ok(())
    }

    fn image_beside(&self, data_dir: &Path) -> ImageBeside<'_> {
        ImageBeside::new(Self::dir(data_dir), self.as_str())
    }

    /// The playlist's image, if it has one.
    pub fn image(&self, data_dir: &Path) -> Option<PathBuf> {
        self.image_beside(data_dir).find()
    }

    /// Copies an image next to the playlist's file, replacing any that it had.
    pub fn set_image(&self, data_dir: &Path, source: &Path) -> Result<PathBuf, PlaylistError> {
        self.image_beside(data_dir).set(source)
    }

    /// Removes the playlist's image, asking for one generated from its covers in its place.
    pub fn remove_image(&self, library: &mut Library) -> Result<(), PlaylistError> {
        self.image_beside(library.data_dir()).remove()?;
        self.refresh_image(library);
        Ok(())
    }

    /// Takes the images of a query that this playlist replaces, chosen and generated, then asks for
    /// one generated from its own covers, which is only made if there isn't a chosen one.
    pub(crate) fn take_images(&self, images: &ImageBeside, library: &mut Library) -> io::Result<()> {
        let moved = images.move_to(&self.image_beside(library.data_dir()));
        self.refresh_image(library);
        moved
    }

    /// Reads the playlist to ask for its generated image. If it can't be read, it is reported, and
    /// none is.
    fn refresh_image(&self, library: &mut Library) {
        match self.read(library) {
            Ok((playlist, _)) => self.request_image(playlist.kind(), playlist.entries(), library),
            Err(error) => eprintln!("can't read {self} for its image: {error}"),
        }
    }

    /// Reads every playlist after a scan, which removed their rows from the library's database, to
    /// write them again. Asks for the generated image of each without a chosen one too, in case its
    /// covers have changed. Any that can't be read are reported and left out.
    ///
    /// Only files written by hand can share a name, of which only the first, by file name, has rows.
    pub(crate) fn refresh_all(library: &mut Library) -> io::Result<()> {
        let mut files = Self::files(library.data_dir())?;
        files.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        let mut names = HashSet::new();
        for file in files {
            let playlist = match file.read(library) {
                Ok((playlist, _)) => playlist,
                Err(error) => {
                    eprintln!("can't read the playlist {file}: {error}");
                    continue;
                },
            };
            if names.insert(playlist.name().clone()) {
                Self::record_tracks(playlist.name(), playlist.entries(), library);
            } else {
                eprintln!("queries can't read the playlist {file}, as another is also called {}", playlist.name());
            }
            if file.image(library.data_dir()).is_none() {
                file.request_image(playlist.kind(), playlist.entries(), library);
            }
        }
        Ok(())
    }

    /// Writes a playlist's rows in the library's database, for queries to read, replacing any that
    /// it had. The file is what is kept, so a failure is only reported, and lasts until the next
    /// scan.
    fn record_tracks(name: &PlaylistName, entries: &[TrackPath], library: &mut Database) {
        if let Err(error) = library.set_playlist_tracks(name.as_str(), entries) {
            eprintln!("can't record the tracks of the playlist {name}: {error}");
        }
    }

    /// Removes a playlist's rows from the library's database, as [`Self::record_tracks`] writes
    /// them.
    fn forget_tracks(name: &PlaylistName, library: &mut Database) {
        if let Err(error) = library.remove_playlist_tracks(name.as_str()) {
            eprintln!("can't forget the tracks of the playlist {name}: {error}");
        }
    }

    /// Asks for the image generated from the covers of four albums of `entries`, which are the
    /// playlist's, as written: a List's first four, and a Set's four with the most tracks. If they
    /// can't be read, it is reported, and none is.
    fn request_image(&self, kind: PlaylistKind, entries: &[TrackPath], library: &mut Library) {
        let grid = match kind {
            PlaylistKind::List => album_covers(entries, library),
            PlaylistKind::Set => covers_by_count(entries, library),
        };
        match grid {
            Ok(grid) => library.request_image(ImageRequest::new(self.path(library.data_dir()), self.0.clone(), grid)),
            Err(error) => eprintln!("can't read the covers of {self}: {error}"),
        }
    }

    /// The image generated from the playlist's covers, if it has one.
    pub fn generated_image(&self, data_dir: &Path) -> Option<PathBuf> {
        self.image_beside(data_dir).generated()
    }

    /// Makes the image generated from `grid`, within the library at `root`, unless it's unchanged
    /// or the playlist has an image of its own. Returns whether it changed.
    pub fn generate_image(&self, data_dir: &Path, grid: &CoverGrid, root: &Path) -> ImageResult<bool> {
        self.image_beside(data_dir).generate(grid, root)
    }
}

/// The covers of the first four distinct albums of `tracks` that have one, as a playlist's or
/// query's generated image has. Tracks that aren't in the library are skipped.
pub(crate) fn album_covers(tracks: &[TrackPath], library: &mut Database) -> QueryResult<CoverGrid> {
    let mut grid = CoverGrid::default();
    let mut reader = PlayReader::new(library);
    for path in tracks {
        if grid.is_full() {
            break;
        }
        if let Some(play) = reader.find(path)?
            && let Some(cover) = play.album().cover()
        {
            grid.add(cover);
        }
    }
    Ok(grid)
}

/// The covers of the four albums with the most of `tracks`, of those that have one, as a Set's
/// generated image has. Albums with as many keep library order. Tracks that aren't in the library
/// aren't counted.
fn covers_by_count(tracks: &[TrackPath], library: &mut Database) -> QueryResult<CoverGrid> {
    // In library order, which keeps each album's tracks together, and the albums in that order.
    let mut counts: Vec<(AlbumDir, usize)> = Vec::new();
    for track in library.tracks_at(tracks)? {
        match counts.last_mut() {
            Some((dir, count)) if dir == track.album_dir() => *count += 1,
            _ => counts.push((track.album_dir().clone(), 1)),
        }
    }
    // A stable sort, which keeps that order for ties.
    counts.sort_by(|(_, a), (_, b)| b.cmp(a));

    let mut grid = CoverGrid::default();
    for (dir, _) in counts {
        if grid.is_full() {
            break;
        }
        if let Some(album) = library.album(&dir).optional()?
            && let Some(cover) = album.cover()
        {
            grid.add(cover);
        }
    }
    Ok(grid)
}

/// Keeps the entries whose tracks `keep` accepts. It is given `None` for those that aren't in the
/// library.
fn retain_by_track(
    entries: &mut Vec<TrackPath>,
    library: &mut Database,
    keep: impl Fn(Option<&Track>) -> bool,
) -> QueryResult<()> {
    let tracks = library.tracks_at(entries)?;
    let by_path: HashMap<&TrackPath, &Track> =
        tracks.iter().map(|track| (track.path(), track)).collect();
    entries.retain(|entry| keep(by_path.get(entry).copied()));
    Ok(())
}

/// An entry of a playlist, by its position and path, as it was shown. The path is checked before
/// it is changed, in case the file changed since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRef {
    pub index: usize,
    pub path: TrackPath,
}

impl EntryRef {
    fn check(&self, entries: &[TrackPath]) -> Result<(), PlaylistError> {
        match entries.get(self.index) {
            Some(path) if *path == self.path => Ok(()),
            _ => Err(PlaylistError::Changed),
        }
    }
}

/// Which entries to remove from a playlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// That entry alone, even if the track is repeated.
    Entry(EntryRef),
    /// Every track of an album.
    Album(AlbumDir),
    /// Every track whose album artist this is.
    Artist(ArtistDir),
    /// Every entry that isn't a track in the library.
    Missing,
}

/// A file's extension, or nothing if it doesn't have one that is UTF-8.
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

    /// Creates an empty playlist, unless its name is taken.
    pub fn create(name: PlaylistName, library: &mut Library) -> Result<PlaylistFile, PlaylistError> {
        PlaylistFile::for_name(&name).check_free(library.data_dir(), None)?;
        Ok(Self::new(name, Vec::new()).write(library)?)
    }

    /// Writes the playlist with a new name, to the file named after it.
    fn rename_and_write(
        &mut self,
        name: PlaylistName,
        library: &mut Library,
    ) -> Result<PlaylistFile, PlaylistError> {
        self.name = name;
        Ok(self.write(library)?)
    }

    fn from_m3u(file: &PlaylistFile, m3u: &M3u, library: &mut Database) -> QueryResult<Self> {
        let entries = K::arrange(m3u.entries().map(TrackPath::from).collect(), library)?;
        Ok(Self::new(file.name_in(m3u), entries))
    }

    /// Reads the tracks of the entries, leaving out those that aren't in the library.
    pub fn resolve(&self, library: &mut Database) -> QueryResult<Resolved> {
        let mut resolved = Resolved::default();
        for (path, track) in self.entries.iter().zip(self.entry_tracks(library)?) {
            match track {
                Some(track) => resolved.tracks.push(track),
                None => resolved.warnings.push(Warning::Missing(path.clone())),
            }
        }
        Ok(resolved)
    }

    /// The track of each entry, in order, or `None` for those that aren't in the library.
    pub fn entry_tracks(&self, library: &mut Database) -> QueryResult<Vec<Option<Arc<Play>>>> {
        let mut reader = PlayReader::new(library);
        self.entries.iter().map(|path| reader.find(path)).collect()
    }

    /// Arranges the entries, then writes them to the file named after the playlist, replacing any
    /// playlist of either kind that is already there.
    pub fn write(&mut self, library: &mut Library) -> Result<PlaylistFile, Error> {
        let file = PlaylistFile::for_name(&self.name);
        self.write_to(&file, library)?;
        Ok(file)
    }

    /// Changes the entries with `edit`, then writes them back to `file`, which they were read from.
    /// Returns the name, what `edit` returned, and how many entries there are once arranged.
    fn edit_and_write<T>(
        mut self,
        file: &PlaylistFile,
        library: &mut Library,
        edit: impl FnOnce(&mut Vec<TrackPath>, &mut Database) -> Result<T, PlaylistError>,
    ) -> Result<(PlaylistName, T, usize), PlaylistError> {
        let value = edit(&mut self.entries, library)?;
        self.write_to(file, library)?;
        file.request_image(K::KIND, &self.entries, library);
        let count = self.entries.len();
        Ok((self.name, value, count))
    }

    /// Arranges the entries, then writes them to `file`. That is usually the file named after the
    /// playlist, but needn't be for a file that was written by hand.
    fn write_to(&mut self, file: &PlaylistFile, library: &mut Library) -> Result<(), Error> {
        self.entries = K::arrange(mem::take(&mut self.entries), library)?;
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
        PlaylistFile::record_tracks(&self.name, &self.entries, library);
        Ok(())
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
    /// The same name and entries as a playlist of kind `K`, which are arranged once it's written.
    fn into_kind<K: Kind>(self) -> Playlist<K> {
        let (name, entries) = match self {
            AnyPlaylist::List(Playlist { name, entries, .. }) => (name, entries),
            AnyPlaylist::Set(Playlist { name, entries, .. }) => (name, entries),
        };
        Playlist::new(name, entries)
    }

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

    pub fn entries(&self) -> &[TrackPath] {
        match self {
            AnyPlaylist::List(playlist) => playlist.entries(),
            AnyPlaylist::Set(playlist) => playlist.entries(),
        }
    }

    pub fn entry_tracks(&self, library: &mut Database) -> QueryResult<Vec<Option<Arc<Play>>>> {
        match self {
            AnyPlaylist::List(playlist) => playlist.entry_tracks(library),
            AnyPlaylist::Set(playlist) => playlist.entry_tracks(library),
        }
    }
}
