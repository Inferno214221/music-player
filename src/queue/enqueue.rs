use std::sync::Arc;

use diesel::QueryResult;

use super::{Play, PlayReader};
use crate::{library::{Database, Library}, model::{AlbumDir, ArtistDir, Track, TrackPath, TracklistPath}, playlist::{Kind, ListFile, Playlist, PlaylistFile, PlaylistName, SetFile}, storage::Error};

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
    List { file: ListFile, name: PlaylistName },
    Set { file: SetFile, name: PlaylistName },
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
    /// Entries of a playlist that were left out, because they aren't in the library.
    pub missing: Vec<TrackPath>,
}

impl Enqueue {
    pub fn modified(self, modifier: Modifier) -> Self {
        Enqueue::Modified(modifier, Box::new(self))
    }

    pub fn shuffled(self) -> Self {
        self.modified(Modifier::Shuffled)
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
        Ok(Resolved { tracks, missing: Vec::new() })
    }

    fn album_tracks(album: &AlbumDir, library: &mut Database) -> QueryResult<Vec<Track>> {
        match library.default_tracklist(album)? {
            Some(tracklist) => library.tracklist_tracks(tracklist.path()),
            None => library.tracks(album),
        }
    }

    fn playlist_tracks<K: Kind>(
        file: &PlaylistFile<K>,
        library: &mut Library,
    ) -> Result<Resolved, Error> {
        let entries = Playlist::read(file, library)?.into_entries();
        let mut reader = PlayReader::new(library);
        let mut resolved = Resolved::default();
        for path in entries {
            match reader.find(&path)? {
                Some(track) => resolved.tracks.push(track),
                None => resolved.missing.push(path),
            }
        }
        Ok(resolved)
    }
}
