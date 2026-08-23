pub mod date;
pub mod deserialize;
pub mod new_types;
pub mod release;
pub mod schema;
pub mod track;

use std::path::Path;

#[derive(Debug, Clone)]
pub struct Tracklist;

// #[derive(Debug, Clone, Deref)]
// pub struct Artist {
//     #[deref]
//     meta: ArtistMetadata,
//     dir: PathBuf,
// }

// impl Artist {
//     pub fn meta(&self) -> &ArtistMetadata {
//         &self.meta
//     }

//     pub fn dir(&self) -> &Path {
//         &self.dir
//     }

//     pub fn icon(&self) -> Option<File> {
//         File::open(self.dir.join("icon.png"))
//             .ok()
//             .or_else(|| File::open(self.dir.join("text.png")).ok())
//     }

//     pub fn text(&self) -> Option<File> {
//         File::open(self.dir.join("text.png"))
//             .ok()
//             .or_else(|| File::open(self.dir.join("icon.png")).ok())
//     }

//     pub fn mug(&self) -> Option<File> {
//         File::open(self.dir.join("mug.jpg"))
//             .ok()
//             .or_else(|| self.icon())
//     }

//     pub fn bg(&self) -> Option<File> {
//         File::open(self.dir.join("bg.jpg")).ok()
//     }
// }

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