//! Smaller copies of the library's images, resized in Rust rather than by the webview, whose scaling
//! samples too few pixels and breaks up thin lines.

use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use derive_more::{Display, Error, From};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
    imageops::FilterType,
};

/// A size that thumbnails are made at, along the image's longer side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThumbnailSize {
    Tiny,
    Small,
    Medium,
    Large,
}

impl ThumbnailSize {
    pub const ALL: [ThumbnailSize; 4] =
        [ThumbnailSize::Tiny, ThumbnailSize::Small, ThumbnailSize::Medium, ThumbnailSize::Large];

    pub const fn pixels(self) -> u32 {
        match self {
            ThumbnailSize::Tiny => 64,
            ThumbnailSize::Small => 192,
            ThumbnailSize::Medium => 384,
            ThumbnailSize::Large => 768,
        }
    }

    /// The size that is exactly `pixels`, if there is one.
    pub fn from_pixels(pixels: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.pixels() == pixels)
    }

    /// The smallest size that is at least `pixels`, which can be fractional, or none if every size
    /// is smaller.
    pub fn fitting(pixels: f64) -> Option<Self> {
        Self::ALL.into_iter().find(|size| f64::from(size.pixels()) >= pixels)
    }
}

#[derive(Debug, Display, Error, From)]
pub enum ThumbnailError {
    #[display("{_0}")]
    Io(io::Error),
    #[display("{_0}")]
    Image(image::ImageError),
    #[display("only JPEGs, PNGs and WebPs are resized")]
    Unsupported,
}

/// How a thumbnail is saved, which is the same format as its original.
#[derive(Debug, Clone, Copy)]
enum Encoding {
    Jpeg,
    Png,
    WebP,
}

impl Encoding {
    const JPEG_QUALITY: u8 = 90;

    fn of(format: Option<ImageFormat>) -> Option<Self> {
        match format? {
            ImageFormat::Jpeg => Some(Encoding::Jpeg),
            ImageFormat::Png => Some(Encoding::Png),
            ImageFormat::WebP => Some(Encoding::WebP),
            _ => None,
        }
    }

    /// Whether an image at `path` is one that is resized, judged by its extension alone, so that
    /// nothing asks for thumbnails of others, such as SVGs.
    fn resizes(path: &Path) -> bool {
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        ImageFormat::from_extension(extension).is_some_and(|format| Self::of(Some(format)).is_some())
    }

    fn write(self, image: &DynamicImage, path: &Path) -> Result<(), ThumbnailError> {
        let mut file = BufWriter::new(File::create(path)?);
        match self {
            // JPEGs have no transparency.
            Encoding::Jpeg => image.to_rgb8()
                .write_with_encoder(JpegEncoder::new_with_quality(&mut file, Self::JPEG_QUALITY))?,
            Encoding::Png => image.write_with_encoder(PngEncoder::new(&mut file))?,
            // `image` only encodes WebPs losslessly, and only from 8-bit RGB or RGBA.
            Encoding::WebP if image.color().has_alpha() => image.to_rgba8()
                .write_with_encoder(WebPEncoder::new_lossless(&mut file))?,
            Encoding::WebP => image.to_rgb8().write_with_encoder(WebPEncoder::new_lossless(&mut file))?,
        }
        file.flush()?;
        Ok(())
    }
}

/// The thumbnails of a library's images, kept in a `thumbnails` directory in its data directory,
/// at `<size>/<path>`, where `<path>` is the original's path relative to the library. Each is made
/// when first asked for. Cheap to clone.
///
/// That includes playlists' and queries' images, as the data directory is within the library, so
/// that theirs are at `<size>/.music-player/playlists/<name>`, and are removed when stale with the
/// rest.
#[derive(Debug, Clone)]
pub struct Thumbnails {
    root: Arc<Path>,
    dir: Arc<Path>,
}

impl Thumbnails {
    const DIR: &str = "thumbnails";
    const FILTER: FilterType = FilterType::Lanczos3;
    /// How long a temporary file is left unchanged before it's taken to be abandoned.
    const ABANDONED: Duration = Duration::from_secs(60);

    /// The thumbnails of the library at `root`, whose own files are in `data_dir`.
    pub fn new(root: Arc<Path>, data_dir: &Path) -> Self {
        Thumbnails { root, dir: data_dir.join(Self::DIR).into() }
    }

    /// The library's root, which images are given relative to.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether the image at `path` can have thumbnails, by its extension: JPEGs, PNGs and WebPs.
    pub fn resizes(path: &Path) -> bool {
        Encoding::resizes(path)
    }

    fn path(&self, image: &Path, size: ThumbnailSize) -> PathBuf {
        self.dir.join(size.pixels().to_string()).join(image)
    }

    /// The file to serve for the image at `image`, relative to the library's root, when it is
    /// shown at `size`. That is its thumbnail, made if it's missing or older than the image, or
    /// the image itself if it's no larger than `size`, as images are never upscaled.
    pub fn serve(&self, image: &Path, size: ThumbnailSize) -> Result<PathBuf, ThumbnailError> {
        let (original, thumbnail) = (self.root.join(image), self.path(image, size));
        if Self::is_fresh(&thumbnail, &original)? {
            return Ok(thumbnail);
        }
        // Only the header is read for this.
        let (width, height) = ImageReader::open(&original)?.with_guessed_format()?.into_dimensions()?;
        if width.max(height) <= size.pixels() {
            return Ok(original);
        }
        Self::make(&original, &thumbnail, size)?;
        Ok(thumbnail)
    }

    /// Whether the thumbnail exists and was made since the original was last modified.
    fn is_fresh(thumbnail: &Path, original: &Path) -> io::Result<bool> {
        let made = match fs::metadata(thumbnail) {
            Ok(metadata) => metadata.modified()?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        Ok(made >= fs::metadata(original)?.modified()?)
    }

    fn make(original: &Path, thumbnail: &Path, size: ThumbnailSize) -> Result<(), ThumbnailError> {
        let reader = ImageReader::open(original)?.with_guessed_format()?;
        let encoding = Encoding::of(reader.format()).ok_or(ThumbnailError::Unsupported)?;
        let mut decoder = reader.into_decoder()?;
        // The webview would turn the original by its EXIF orientation, which the thumbnail loses.
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        let resized = image.resize(size.pixels(), size.pixels(), Self::FILTER);

        let (Some(dir), Some(name)) = (thumbnail.parent(), thumbnail.file_name()) else {
            unreachable!("a thumbnail is always a file in a directory");
        };
        fs::create_dir_all(dir)?;
        // Written beside it first, so that a request at the same time never reads part of it. The
        // name starts with `.`, so it is never taken for a thumbnail.
        let temporary = dir.join(format!(".{}.{:016x}.new", name.to_string_lossy(), fastrand::u64(..)));
        let written = encoding.write(&resized, &temporary)
            .and_then(|()| Ok(fs::rename(&temporary, thumbnail)?));
        if written.is_err() {
            // It may not exist, if creating it failed.
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    /// Removes the thumbnails that are no longer needed: those whose original is missing or has
    /// been modified since. That includes originals that are now no larger than the thumbnail, as
    /// no thumbnail is made of those. Sizes that are no longer made go too, as do temporary files
    /// left by thumbnails that were never finished, and directories left empty.
    ///
    /// Another thumbnail can be made meanwhile. At worst, it's removed or fails, and is made again
    /// when next asked for.
    pub fn remove_stale(&self) -> io::Result<()> {
        let sizes = match fs::read_dir(&self.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            sizes => sizes?,
        };
        for entry in sizes {
            let entry = entry?;
            let is_dir = entry.file_type()?.is_dir();
            let size = entry.file_name().to_str()
                .and_then(|name| name.parse().ok())
                .and_then(ThumbnailSize::from_pixels);
            match (is_dir, size) {
                (true, Some(_)) => self.remove_stale_within(&entry.path(), Path::new(""))?,
                (true, None) => fs::remove_dir_all(entry.path())?,
                (false, _) => Self::remove_file(&entry.path())?,
            }
        }
        Ok(())
    }

    /// Removes the stale thumbnails within `dir`, which has the thumbnails of the images in
    /// `image_dir`, relative to the library's root.
    fn remove_stale_within(&self, dir: &Path, image_dir: &Path) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let (path, image) = (entry.path(), image_dir.join(entry.file_name()));
            if entry.file_type()?.is_dir() {
                self.remove_stale_within(&path, &image)?;
                match fs::remove_dir(&path) {
                    Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {},
                    removed => removed?,
                }
            } else if Self::is_stale(&path, &self.root.join(&image))? {
                Self::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// Whether a file among the thumbnails is no longer needed.
    fn is_stale(path: &Path, original: &Path) -> io::Result<bool> {
        // A temporary file, which is only left once it's been abandoned for some time, as it may
        // be being written.
        if path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(b".")) {
            let modified = fs::metadata(path)?.modified()?;
            let age = SystemTime::now().duration_since(modified).unwrap_or_default();
            return Ok(age > Self::ABANDONED);
        }
        match Self::is_fresh(path, original) {
            Ok(fresh) => Ok(!fresh),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(error),
        }
    }

    /// Removes a file, which may already have been removed.
    fn remove_file(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        path::Path,
        sync::Arc,
        time::{Duration, SystemTime},
    };

    use image::{ColorType, ImageFormat, ImageReader, Rgba, RgbaImage};
    use tempfile::TempDir;

    use super::{ThumbnailSize, Thumbnails};

    struct Fixture {
        library: TempDir,
        thumbnails: Thumbnails,
    }

    impl Fixture {
        fn new() -> Self {
            let library = TempDir::new().unwrap();
            let root: Arc<Path> = library.path().into();
            let thumbnails = Thumbnails::new(Arc::clone(&root), &root.join(".music-player"));
            Fixture { library, thumbnails }
        }

        /// Saves a half-transparent image of `width` by `height` at `path`, in the format of its
        /// extension.
        fn image(&self, path: &str, width: u32, height: u32) {
            let path = self.library.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let image = RgbaImage::from_pixel(width, height, Rgba([200, 100, 50, 128]));
            let image = image::DynamicImage::ImageRgba8(image);
            match ImageFormat::from_path(&path).unwrap() {
                ImageFormat::Jpeg => image.to_rgb8().save(&path).unwrap(),
                _ => image.save(&path).unwrap(),
            }
        }

        fn set_modified(&self, path: &Path, time: SystemTime) {
            File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
        }
    }

    fn dimensions(path: &Path) -> (u32, u32) {
        image::image_dimensions(path).unwrap()
    }

    #[test]
    fn sizes_are_found_by_their_pixels() {
        for size in ThumbnailSize::ALL {
            assert_eq!(ThumbnailSize::from_pixels(size.pixels()), Some(size));
        }
        assert_eq!(ThumbnailSize::from_pixels(100), None);
    }

    #[test]
    fn shown_sizes_round_up() {
        assert_eq!(ThumbnailSize::fitting(0.0), Some(ThumbnailSize::Tiny));
        assert_eq!(ThumbnailSize::fitting(40.0), Some(ThumbnailSize::Tiny));
        assert_eq!(ThumbnailSize::fitting(64.0), Some(ThumbnailSize::Tiny));
        assert_eq!(ThumbnailSize::fitting(64.5), Some(ThumbnailSize::Small));
        assert_eq!(ThumbnailSize::fitting(768.0), Some(ThumbnailSize::Large));
        assert_eq!(ThumbnailSize::fitting(768.1), None);
    }

    #[test]
    fn larger_images_are_resized_along_their_longer_side() {
        let fixture = Fixture::new();
        fixture.image("A/X/cover.jpg", 1000, 500);
        let served = fixture.thumbnails.serve(Path::new("A/X/cover.jpg"), ThumbnailSize::Small).unwrap();
        assert_eq!(served, fixture.library.path().join(".music-player/thumbnails/192/A/X/cover.jpg"));
        assert_eq!(dimensions(&served), (192, 96));
        assert_eq!(ImageFormat::from_path(&served).unwrap(), ImageFormat::Jpeg);
        assert_eq!(image::guess_format(&fs::read(&served).unwrap()).unwrap(), ImageFormat::Jpeg);
    }

    #[test]
    fn pngs_keep_their_transparency() {
        let fixture = Fixture::new();
        fixture.image("A/text.png", 300, 900);
        let served = fixture.thumbnails.serve(Path::new("A/text.png"), ThumbnailSize::Tiny).unwrap();
        assert_eq!(dimensions(&served), (21, 64));
        let decoded = ImageReader::open(&served).unwrap().decode().unwrap();
        assert_eq!(decoded.color(), ColorType::Rgba8);
    }

    #[test]
    fn webps_stay_webps_with_their_transparency() {
        let fixture = Fixture::new();
        fixture.image(".music-player/playlists/Road Trip.webp", 500, 1000);
        let image = Path::new(".music-player/playlists/Road Trip.webp");
        let served = fixture.thumbnails.serve(image, ThumbnailSize::Small).unwrap();
        assert_eq!(dimensions(&served), (96, 192));
        assert_eq!(image::guess_format(&fs::read(&served).unwrap()).unwrap(), ImageFormat::WebP);
        let decoded = ImageReader::open(&served).unwrap().decode().unwrap();
        assert_eq!(decoded.color(), ColorType::Rgba8);
    }

    #[test]
    fn only_jpegs_pngs_and_webps_are_resized() {
        for path in ["a/cover.jpg", "a/cover.JPEG", "text.png", "Road Trip.webp"] {
            assert!(Thumbnails::resizes(Path::new(path)), "{path}");
        }
        for path in ["Road Trip.svg", "1 - Song.flac", "cover"] {
            assert!(!Thumbnails::resizes(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn images_no_larger_are_served_as_they_are() {
        let fixture = Fixture::new();
        fixture.image("A/mug.jpg", 384, 200);
        for size in [ThumbnailSize::Medium, ThumbnailSize::Large] {
            let served = fixture.thumbnails.serve(Path::new("A/mug.jpg"), size).unwrap();
            assert_eq!(served, fixture.library.path().join("A/mug.jpg"));
        }
        assert!(!fixture.library.path().join(".music-player/thumbnails").exists());
    }

    #[test]
    fn thumbnails_are_kept_until_their_original_changes() {
        let fixture = Fixture::new();
        fixture.image("A/X/cover.jpg", 1000, 1000);
        let (image, size) = (Path::new("A/X/cover.jpg"), ThumbnailSize::Small);
        let served = fixture.thumbnails.serve(image, size).unwrap();
        // Older than when it was made, but not older than the original.
        let original = fixture.library.path().join(image);
        let made = fs::metadata(&original).unwrap().modified().unwrap();
        fixture.set_modified(&served, made);
        assert_eq!(fixture.thumbnails.serve(image, size).unwrap(), served);
        assert_eq!(fs::metadata(&served).unwrap().modified().unwrap(), made);

        // A larger original replaces it, which makes it older.
        fixture.image("A/X/cover.jpg", 2000, 1000);
        fixture.set_modified(&served, made - Duration::from_secs(60));
        assert_eq!(fixture.thumbnails.serve(image, size).unwrap(), served);
        assert_eq!(dimensions(&served), (192, 96));
    }

    #[test]
    fn an_original_that_has_become_smaller_is_served_instead() {
        let fixture = Fixture::new();
        fixture.image("A/X/cover.jpg", 1000, 1000);
        let (image, size) = (Path::new("A/X/cover.jpg"), ThumbnailSize::Small);
        let served = fixture.thumbnails.serve(image, size).unwrap();
        fixture.image("A/X/cover.jpg", 100, 100);
        fixture.set_modified(&served, SystemTime::UNIX_EPOCH);
        assert_eq!(fixture.thumbnails.serve(image, size).unwrap(), fixture.library.path().join(image));
    }

    #[test]
    fn missing_and_unreadable_images_are_errors() {
        let fixture = Fixture::new();
        assert!(fixture.thumbnails.serve(Path::new("A/X/cover.jpg"), ThumbnailSize::Small).is_err());
        fs::create_dir_all(fixture.library.path().join("A")).unwrap();
        fs::write(fixture.library.path().join("A/mug.jpg"), b"not an image").unwrap();
        assert!(fixture.thumbnails.serve(Path::new("A/mug.jpg"), ThumbnailSize::Small).is_err());
        let left = fs::read_dir(fixture.library.path().join("A")).unwrap().count();
        assert_eq!(left, 1);
    }

    #[test]
    fn removing_stale_thumbnails_keeps_fresh_ones() {
        let fixture = Fixture::new();
        for image in ["A/X/cover.jpg", "A/Y/cover.jpg", "A/Z/cover.jpg", "A/mug.jpg"] {
            fixture.image(image, 500, 500);
        }
        let serve = |image: &str| fixture.thumbnails.serve(Path::new(image), ThumbnailSize::Small).unwrap();
        let (kept, missing, modified, smaller) =
            (serve("A/mug.jpg"), serve("A/X/cover.jpg"), serve("A/Y/cover.jpg"), serve("A/Z/cover.jpg"));
        fs::remove_dir_all(fixture.library.path().join("A/X")).unwrap();
        for (thumbnail, image, width) in [(&modified, "A/Y/cover.jpg", 600), (&smaller, "A/Z/cover.jpg", 100)] {
            fixture.set_modified(thumbnail, SystemTime::UNIX_EPOCH);
            fixture.image(image, width, width);
        }

        fixture.thumbnails.remove_stale().unwrap();
        assert!(kept.exists());
        for thumbnail in [&missing, &modified, &smaller] {
            assert!(!thumbnail.exists(), "{}", thumbnail.display());
        }
        // Directories left empty go too.
        assert!(!missing.parent().unwrap().exists());
    }

    #[test]
    fn removing_stale_thumbnails_reaches_the_data_directory() {
        let fixture = Fixture::new();
        for image in [".music-player/playlists/A.jpg", ".music-player/queries/B.png"] {
            fixture.image(image, 500, 500);
        }
        let serve = |image: &str| fixture.thumbnails.serve(Path::new(image), ThumbnailSize::Small).unwrap();
        let (kept, removed) = (serve(".music-player/playlists/A.jpg"), serve(".music-player/queries/B.png"));
        fs::remove_file(fixture.library.path().join(".music-player/queries/B.png")).unwrap();

        fixture.thumbnails.remove_stale().unwrap();
        assert!(kept.exists());
        assert!(!removed.exists());
    }

    #[test]
    fn removing_stale_thumbnails_removes_what_is_never_made() {
        let fixture = Fixture::new();
        fixture.image("A/mug.jpg", 500, 500);
        let kept = fixture.thumbnails.serve(Path::new("A/mug.jpg"), ThumbnailSize::Small).unwrap();
        let dir = fixture.library.path().join(".music-player/thumbnails");
        fs::create_dir_all(dir.join("100/A")).unwrap();
        fs::write(dir.join("100/A/mug.jpg"), b"").unwrap();
        fs::write(dir.join("stray"), b"").unwrap();
        let (abandoned, writing) = (dir.join("192/A/.mug.jpg.1.new"), dir.join("192/A/.mug.jpg.2.new"));
        fs::write(&abandoned, b"").unwrap();
        fs::write(&writing, b"").unwrap();
        fixture.set_modified(&abandoned, SystemTime::now() - Duration::from_secs(120));

        fixture.thumbnails.remove_stale().unwrap();
        assert!(kept.exists());
        assert!(writing.exists());
        for removed in [dir.join("100"), dir.join("stray"), abandoned] {
            assert!(!removed.exists(), "{}", removed.display());
        }
    }

    #[test]
    fn removing_stale_thumbnails_needs_none_to_have_been_made() {
        Fixture::new().thumbnails.remove_stale().unwrap();
    }
}
