use std::{collections::HashMap, sync::Arc};

use derive_more::Deref;
use diesel::QueryResult;

use crate::{library::Database, model::{Album, AlbumDir, Artist, ArtistDir, Track, TrackPath}};

/// A track to play, with the details of its album and album artist.
#[derive(Debug, PartialEq, Eq, Deref)]
pub struct Play {
    #[deref]
    track: Track,
    album: Arc<Album>,
    artist: Arc<Artist>,
}

impl Play {
    pub fn track(&self) -> &Track {
        &self.track
    }

    pub fn album(&self) -> &Album {
        &self.album
    }

    /// The album artist.
    pub fn artist(&self) -> &Artist {
        &self.artist
    }
}

/// Reads tracks to play from the library, sharing their albums and artists.
pub struct PlayReader<'a> {
    library: &'a mut Database,
    albums: HashMap<AlbumDir, Arc<Album>>,
    artists: HashMap<ArtistDir, Arc<Artist>>,
}

impl<'a> PlayReader<'a> {
    pub fn new(library: &'a mut Database) -> Self {
        PlayReader { library, albums: HashMap::new(), artists: HashMap::new() }
    }

    /// Returns `None` if the track isn't in the library.
    pub fn find(&mut self, path: &TrackPath) -> QueryResult<Option<Arc<Play>>> {
        match self.library.track(path)? {
            Some(track) => self.read(track).map(Some),
            None => Ok(None),
        }
    }

    pub fn read_all(&mut self, tracks: Vec<Track>) -> QueryResult<Vec<Arc<Play>>> {
        tracks.into_iter().map(|track| self.read(track)).collect()
    }

    fn read(&mut self, track: Track) -> QueryResult<Arc<Play>> {
        let album = match self.albums.get(track.album_dir()) {
            Some(album) => Arc::clone(album),
            None => {
                let album = Arc::new(self.library.album(track.album_dir())?);
                self.albums.insert(track.album_dir().clone(), Arc::clone(&album));
                album
            },
        };
        let artist = match self.artists.get(track.artist_dir()) {
            Some(artist) => Arc::clone(artist),
            None => {
                let artist = Arc::new(self.library.artist(track.artist_dir())?);
                self.artists.insert(track.artist_dir().clone(), Arc::clone(&artist));
                artist
            },
        };
        Ok(Arc::new(Play { track, album, artist }))
    }
}
