//! The library's images: the current track's cover, and smaller copies of images for the interface.

mod cover;
mod thumbnail;

pub use cover::{CoverCache, CoverCandidates, CoverSource, EmbeddedCover};
pub use thumbnail::{ThumbnailError, ThumbnailSize, Thumbnails};
