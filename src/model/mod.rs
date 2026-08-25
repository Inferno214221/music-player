pub mod artist;
pub mod date;
pub mod deserialize;
pub mod new_types;
pub mod parse_metadata;
pub mod release;
pub mod schema;
pub mod track;

use std::path::Path;

#[derive(Debug, Clone)]
pub struct Tracklist;

// Owns all tracks, albums and artists
#[derive(Debug, Clone)]
pub struct Library {
    // track: BTreeMap<ArcStr, Arc<Track>>,
    // album: BTreeMap<ArcStr, Arc<Release>>,
    // artist: BTreeMap<ArcStr, Arc<Artist>>,
}

impl Library {
    pub fn open_directory(_dir: &Path) -> Library {
        // Walk the directory, assuming the Artist/Album/ structure
        todo!()
    }
}

pub struct History;

pub struct Queue;

pub struct Playlist;
pub struct Set;

pub trait Enqueque {}
pub trait Shuffle: Enqueque {}
pub trait Play {}
pub trait Collection: Enqueque + Shuffle {}