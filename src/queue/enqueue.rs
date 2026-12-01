use std::sync::Arc;

use diesel::QueryResult;

use super::{Play, PlayReader};
use crate::{library::Database, model::{AlbumDir, ArtistDir, Track, TrackPath, TracklistPath}};

/// Anything that yields tracks to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Enqueue {
    Track(TrackPath),
    /// The album's default tracklist, or every track if it doesn't have one.
    Album(AlbumDir),
    Tracklist(TracklistPath),
    /// Each of the artist's albums.
    Artist(ArtistDir),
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

impl Enqueue {
    pub fn modified(self, modifier: Modifier) -> Self {
        Enqueue::Modified(modifier, Box::new(self))
    }

    pub fn shuffled(self) -> Self {
        self.modified(Modifier::Shuffled)
    }

    /// Reads the tracks from the library. Each call shuffles again, so the result must be held.
    pub fn resolve(&self, library: &mut Database) -> QueryResult<Vec<Arc<Play>>> {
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
            Enqueue::Modified(modifier, item) => {
                let mut tracks = item.resolve(library)?;
                modifier.apply(&mut tracks);
                return Ok(tracks);
            },
        };
        PlayReader::new(library).read_all(tracks)
    }

    fn album_tracks(album: &AlbumDir, library: &mut Database) -> QueryResult<Vec<Track>> {
        match library.default_tracklist(album)? {
            Some(tracklist) => library.tracklist_tracks(tracklist.path()),
            None => library.tracks(album),
        }
    }
}
