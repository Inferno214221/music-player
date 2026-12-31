//! The library's images: the current track's cover, songs' booklet pages, smaller copies of images
//! for the interface, and images made for playlists and queries from their covers.

mod booklet;
mod cover;
mod grid;
mod thumbnail;

use std::{
    fs::{self, File},
    io::{BufRead, BufWriter, Seek, Write},
    path::Path,
};

use image::{DynamicImage, ImageDecoder, ImageReader, ImageResult};

pub use booklet::BookletPage;
pub use cover::{CoverCache, CurrentCover, EmbeddedCover};
pub use grid::CoverGrid;
pub use thumbnail::{ThumbnailError, ThumbnailSize, Thumbnails};

/// Decodes an image, turned by its EXIF orientation, which is lost once it's saved again.
fn decode<R: BufRead + Seek>(reader: ImageReader<R>) -> ImageResult<DynamicImage> {
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Writes a file with `write`, replacing any that is at `path`, creating its directory if needed.
/// It's written beside it first, so that a request at the same time never reads part of it, and a
/// failure leaves the old file. That name starts with `.`, so it is never taken for an image.
fn replace_file(path: &Path, write: impl FnOnce(&mut BufWriter<File>) -> ImageResult<()>) -> ImageResult<()> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        unreachable!("an image is always a file in a directory");
    };
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!(".{}.{:016x}.new", name.to_string_lossy(), fastrand::u64(..)));
    let written = File::create(&temporary).map_err(Into::into).and_then(|file| {
        let mut file = BufWriter::new(file);
        write(&mut file)?;
        file.flush()?;
        Ok(fs::rename(&temporary, path)?)
    });
    if written.is_err() {
        // It may not exist, if creating it failed.
        let _ = fs::remove_file(&temporary);
    }
    written
}
