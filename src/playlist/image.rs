//! Images kept beside a playlist's or query's file, named after it.

use std::{fs, io, path::{Path, PathBuf}};

use super::PlaylistError;

/// Where the image of a file is kept: in the same directory, with the same stem.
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

    /// Copies an image, replacing any that there was. It may be a JPEG, PNG, WebP or SVG.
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
        Ok(path)
    }

    pub(crate) fn remove(&self) -> io::Result<()> {
        match self.find() {
            Some(image) => fs::remove_file(image),
            None => Ok(()),
        }
    }

    /// Moves the image, if there is one, to be beside the file with another stem.
    pub(crate) fn rename(&self, stem: &str) -> io::Result<()> {
        match self.find() {
            Some(image) => fs::rename(&image, ImageBeside::new(self.dir.clone(), stem).path(extension(&image))),
            None => Ok(()),
        }
    }
}

fn extension(path: &Path) -> &str {
    path.extension().and_then(|extension| extension.to_str()).unwrap_or_default()
}
