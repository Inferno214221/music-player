use std::sync::Arc;

use derive_more::Display;
use diesel::QueryResult;

use super::{Play, PlayReader};
use crate::{library::{Database, Library}, model::{AlbumDir, ArtistDir, Track, TrackPath, TracklistPath}, playlist::{PlaylistFile, PlaylistKind, PlaylistName, UnknownType}, storage::Error};

/// Anything that yields tracks to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Enqueue {
    Track(TrackPath),
    /// The album's default tracklist, or every track if it doesn't have one.
    Album(AlbumDir),
    Tracklist(TracklistPath),
    /// Each of the artist's albums.
    Artist(ArtistDir),
    /// With the playlist's name when it was queued, as only its file identifies it.
    List { file: PlaylistFile, name: PlaylistName },
    Set { file: PlaylistFile, name: PlaylistName },
    Modified(Modifier, Box<Enqueue>),
}

/// Changes the tracks of the item that it wraps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Shuffled,
}

impl Modifier {
    fn apply(self, tracks: &mut [Arc<Play>]) {
        match self {
            Modifier::Shuffled => fastrand::shuffle(tracks),
        }
    }
}

/// The tracks that an item yielded.
#[derive(Debug, Default)]
pub struct Resolved {
    pub tracks: Vec<Arc<Play>>,
    pub warnings: Vec<Warning>,
}

/// A problem with an item that didn't stop it being queued.
#[derive(Debug, Display, Clone, PartialEq, Eq)]
pub enum Warning {
    /// An entry of a playlist that was left out.
    #[display("{_0} wasn't queued, because it isn't in the library")]
    Missing(TrackPath),
    #[display("{_0}")]
    UnknownType(UnknownType),
}

impl Enqueue {
    pub fn modified(self, modifier: Modifier) -> Self {
        Enqueue::Modified(modifier, Box::new(self))
    }

    pub fn shuffled(self) -> Self {
        self.modified(Modifier::Shuffled)
    }

    /// Whether this is a single track, with or without modifiers.
    pub fn is_track(&self) -> bool {
        match self {
            Enqueue::Track(_) => true,
            Enqueue::Modified(_, inner) => inner.is_track(),
            _ => false,
        }
    }

    /// A List or Set, whichever the file was when it was read.
    pub fn playlist(kind: PlaylistKind, file: PlaylistFile, name: PlaylistName) -> Self {
        match kind {
            PlaylistKind::List => Enqueue::List { file, name },
            PlaylistKind::Set => Enqueue::Set { file, name },
        }
    }

    /// Reads the tracks from the library. Each call shuffles again, so the result must be held.
    pub fn resolve(&self, library: &mut Library) -> Result<Resolved, Error> {
        let tracks = match self {
            Enqueue::Track(path) => library.track(path)?.into_iter().collect(),
            Enqueue::Album(dir) => Self::album_tracks(dir, library)?,
            Enqueue::Tracklist(path) => library.tracklist_tracks(path)?,
            Enqueue::Artist(dir) => {
                let mut tracks = Vec::new();
                for album in library.albums(dir)? {
                    tracks.extend(Self::album_tracks(album.dir(), library)?);
                }
                tracks
            },
            Enqueue::List { file, .. } => return Self::playlist_tracks(file, library),
            Enqueue::Set { file, .. } => return Self::playlist_tracks(file, library),
            Enqueue::Modified(modifier, item) => {
                let mut resolved = item.resolve(library)?;
                modifier.apply(&mut resolved.tracks);
                return Ok(resolved);
            },
        };
        let tracks = PlayReader::new(library).read_all(tracks)?;
        Ok(Resolved { tracks, warnings: Vec::new() })
    }

    fn album_tracks(album: &AlbumDir, library: &mut Database) -> QueryResult<Vec<Track>> {
        match library.default_tracklist(album)? {
            Some(tracklist) => library.tracklist_tracks(tracklist.path()),
            None => library.tracks(album),
        }
    }

    /// The file's tracks, arranged as whichever kind it is now, which may have changed.
    fn playlist_tracks(file: &PlaylistFile, library: &mut Library) -> Result<Resolved, Error> {
        let (playlist, unknown) = file.read(library)?;
        let mut resolved = playlist.resolve(library)?;
        if let Some(unknown) = unknown {
            resolved.warnings.insert(0, Warning::UnknownType(unknown));
        }
        Ok(resolved)
    }
}
