//! Images kept beside a playlist's or query's file, named after it.

use std::{fs, io, path::{Path, PathBuf}};

use image::ImageResult;

use super::PlaylistError;
use crate::artwork::CoverGrid;

/// Where the image of a file is kept: in the same directory, with the same stem. That is the image
/// that was chosen for it, or else one generated from its covers, as `<stem>.generated.jpg`. Stems
/// never contain `.`, so that can't be another file's chosen image.
pub(crate) struct ImageBeside<'a> {
    dir: PathBuf,
    stem: &'a str,
}

impl<'a> ImageBeside<'a> {
    /// The extensions of images, as they are named once copied.
    const EXTENSIONS: [&str; 4] = ["jpg", "png", "webp", "svg"];

    pub(crate) fn new(dir: PathBuf, stem: &'a str) -> Self {
        ImageBeside { dir, stem }
    }

    /// The image, if there is one.
    pub(crate) fn find(&self) -> Option<PathBuf> {
        Self::EXTENSIONS.into_iter()
            .map(|extension| self.path(extension))
            .find(|path| path.is_file())
    }

    fn path(&self, extension: &str) -> PathBuf {
        self.dir.join(format!("{}.{extension}", self.stem))
    }

    fn generated_path(&self) -> PathBuf {
        self.path("generated.jpg")
    }

    /// The image generated from its covers, if there is one.
    pub(crate) fn generated(&self) -> Option<PathBuf> {
        Some(self.generated_path()).filter(|path| path.is_file())
    }

    /// Makes the generated image from `grid`'s images, within the library at `root`, unless it was
    /// already made from them. With a chosen image, or no images, there is none. Returns whether it
    /// changed.
    pub(crate) fn generate(&self, grid: &CoverGrid, root: &Path) -> ImageResult<bool> {
        if grid.is_empty() || self.find().is_some() {
            return Ok(self.remove_generated()?);
        }
        grid.write(root, &self.generated_path())
    }

    /// Removes the generated image, returning whether there was one.
    fn remove_generated(&self) -> io::Result<bool> {
        match fs::remove_file(self.generated_path()) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Copies an image, replacing any that there was, including the generated one. It may be a
    /// JPEG, PNG, WebP or SVG.
    pub(crate) fn set(&self, source: &Path) -> Result<PathBuf, PlaylistError> {
        let extension = match extension(source).to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => "jpg",
            "png" => "png",
            "webp" => "webp",
            "svg" => "svg",
            _ => return Err(PlaylistError::UnsupportedImage(source.to_path_buf())),
        };
        let path = self.path(extension);
        // Copied beside it first, so that a failed copy leaves the old image. Stems never start
        // with `.`, so this can't be another file's.
        let temporary = self.dir.join(format!(".{}.{extension}.new", self.stem));
        fs::copy(source, &temporary)?;
        self.remove()?;
        fs::rename(&temporary, &path)?;
        self.remove_generated()?;
        Ok(path)
    }

    /// Removes the chosen image, leaving any generated one.
    pub(crate) fn remove(&self) -> io::Result<()> {
        match self.find() {
            Some(image) => fs::remove_file(image),
            None => Ok(()),
        }
    }

    /// Removes both the chosen image and the generated one, as when the file is deleted.
    pub(crate) fn remove_all(&self) -> io::Result<()> {
        self.remove()?;
        self.remove_generated().map(drop)
    }

    /// Moves the images, chosen and generated, to be beside the file with another stem.
    pub(crate) fn rename(&self, stem: &str) -> io::Result<()> {
        let renamed = ImageBeside::new(self.dir.clone(), stem);
        if let Some(image) = self.find() {
            fs::rename(&image, renamed.path(extension(&image)))?;
        }
        if let Some(generated) = self.generated() {
            fs::rename(generated, renamed.generated_path())?;
        }
        Ok(())
    }
}

fn extension(path: &Path) -> &str {
    path.extension().and_then(|extension| extension.to_str()).unwrap_or_default()
}
