//! Images made from up to four covers or mugs, for playlists and queries without one of their own.

use std::{fs, path::{Path, PathBuf}, time::UNIX_EPOCH};

use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageError, ImageReader, ImageResult, Rgba, RgbaImage,
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
};

use super::{decode, replace_file};

/// Up to four distinct images, by their paths relative to the library's root, to make one image
/// of. One is shown alone. More are shown in a 2×2 grid, left to right then top to bottom, with
/// the placeholder's background in any cells left over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverGrid(Vec<PathBuf>);

impl CoverGrid {
    /// The width and height of the image made, in pixels.
    pub const SIZE: u32 = 768;
    const CELLS: usize = 4;
    /// The placeholder's background, `--inf-grey1`.
    const BACKGROUND: Rgba<u8> = Rgba([0x16, 0x17, 0x1e, 0xff]);
    const FILTER: FilterType = FilterType::Lanczos3;
    const JPEG_QUALITY: u8 = 90;

    /// The first four distinct images of `images`, which is read no further than that.
    pub fn new(images: impl IntoIterator<Item = impl AsRef<Path>>) -> Self {
        let mut grid = CoverGrid::default();
        for image in images {
            if grid.is_full() {
                break;
            }
            grid.add(image.as_ref());
        }
        grid
    }

    /// Adds an image, unless it already has it or is full.
    pub fn add(&mut self, image: &Path) {
        if !self.is_full() && !self.0.iter().any(|chosen| chosen == image) {
            self.0.push(image.to_path_buf());
        }
    }

    pub fn images(&self) -> &[PathBuf] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether it has all four images, so that no more are needed.
    pub fn is_full(&self) -> bool {
        self.0.len() == Self::CELLS
    }

    /// Makes the image as a JPEG at `path`, from the images within `root`, unless the one there was
    /// already made from the same images, and they haven't changed since. Returns whether it was
    /// made.
    ///
    /// Images that can't be read are left out, and the rest take their places.
    pub fn write(&self, root: &Path, path: &Path) -> ImageResult<bool> {
        // Read before the images, so that one that changes meanwhile is noticed next time.
        let sources = self.sources(root);
        if Self::sources_of(path).as_ref() == Some(&sources) {
            return Ok(false);
        }
        let image = DynamicImage::ImageRgba8(self.draw(root)).to_rgb8();
        replace_file(path, |file| {
            let mut encoder = JpegEncoder::new_with_quality(file, Self::JPEG_QUALITY);
            encoder.set_exif_metadata(sources).map_err(ImageError::Unsupported)?;
            image.write_with_encoder(encoder)
        })?;
        Ok(true)
    }

    fn draw(&self, root: &Path) -> RgbaImage {
        let images: Vec<DynamicImage> = self.0.iter()
            .filter_map(|path| match Self::open(&root.join(path)) {
                Ok(image) => Some(image),
                Err(error) => {
                    eprintln!("can't read {} for a playlist's image: {error}", path.display());
                    None
                },
            })
            .collect();
        let mut canvas = RgbaImage::from_pixel(Self::SIZE, Self::SIZE, Self::BACKGROUND);
        match images.as_slice() {
            [only] => Self::place(&mut canvas, only, Self::SIZE, 0, 0),
            images => {
                let cell = Self::SIZE / 2;
                for (index, image) in (0..).zip(images) {
                    Self::place(&mut canvas, image, cell, index % 2 * cell, index / 2 * cell);
                }
            },
        }
        canvas
    }

    fn open(path: &Path) -> ImageResult<DynamicImage> {
        decode(ImageReader::open(path)?.with_guessed_format()?)
    }

    /// Draws `image` over `canvas` as a square of `size` at `x` and `y`, cropped from its centre to
    /// fill it. Any transparency shows the background.
    fn place(canvas: &mut RgbaImage, image: &DynamicImage, size: u32, x: u32, y: u32) {
        let filled = image.resize_to_fill(size, size, Self::FILTER).to_rgba8();
        imageops::overlay(canvas, &filled, x.into(), y.into());
    }

    /// The tag of EXIF's `ImageDescription`.
    const DESCRIPTION: u16 = 0x010e;
    /// The type of an EXIF field that is text, ended by a NUL.
    const ASCII: u16 = 2;
    /// Where the description's text starts, after the header and the only IFD.
    const TEXT_OFFSET: u32 = 8 + 2 + 12 + 4;

    /// A line that describes the image at `path`, relative to `root`, which changes if it does: its
    /// path, when it was modified, in nanoseconds since 1970, and its size, separated by tabs. An
    /// image that can't be found has only its path. A path that isn't UTF-8 is written lossily, as
    /// the line is only compared.
    ///
    /// Its time alone wouldn't do, as an image can be replaced by one with the same time, nor would
    /// comparing it to when the grid was made, as an image can be replaced by an older one.
    fn source(root: &Path, path: &Path) -> String {
        let shown = path.to_string_lossy();
        let found = fs::metadata(root.join(path))
            .and_then(|metadata| Ok((metadata.modified()?, metadata.len())));
        match found {
            Ok((modified, size)) => {
                // Times before 1970 aren't told apart, but nothing should have one.
                let modified = modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
                format!("{shown}\t{modified}\t{size}")
            },
            Err(_) => shown.into_owned(),
        }
    }

    /// The images, within `root`, as a minimal EXIF block, which has only an `ImageDescription`
    /// with a line for each.
    ///
    /// It always fits in a JPEG's segment, of up to 65,527 bytes after its length and `Exif\0\0`,
    /// as four paths are at most 4,096 bytes each. So the image is never made again needlessly,
    /// which would change it, and have whatever shows it, such as a query's page, run it again.
    fn sources(&self, root: &Path) -> Vec<u8> {
        let lines: Vec<_> = self.0.iter().map(|path| Self::source(root, path)).collect();
        Self::exif(&lines.join("\n"))
    }

    /// A minimal EXIF block, which has only an `ImageDescription`.
    fn exif(description: &str) -> Vec<u8> {
        let mut text = description.as_bytes().to_vec();
        text.push(0);
        let count = u32::try_from(text.len()).expect("four paths are far shorter than 4 GiB");

        // Little-endian, with the only IFD straight after the header, at 8.
        let mut exif = Vec::with_capacity(Self::TEXT_OFFSET as usize + text.len());
        exif.extend_from_slice(b"II*\0");
        exif.extend_from_slice(&8_u32.to_le_bytes());
        // The IFD, with one entry.
        exif.extend_from_slice(&1_u16.to_le_bytes());
        exif.extend_from_slice(&Self::DESCRIPTION.to_le_bytes());
        exif.extend_from_slice(&Self::ASCII.to_le_bytes());
        exif.extend_from_slice(&count.to_le_bytes());
        // A value of up to four bytes is kept in place of its offset.
        let inline = text.len() <= 4;
        if inline {
            text.resize(4, 0);
            exif.extend_from_slice(&text);
        } else {
            exif.extend_from_slice(&Self::TEXT_OFFSET.to_le_bytes());
        }
        // There is no next IFD.
        exif.extend_from_slice(&0_u32.to_le_bytes());
        if !inline {
            exif.extend_from_slice(&text);
        }
        exif
    }

    /// The EXIF block of the JPEG at `path`, which describes its images if this made it. Only its
    /// headers are decoded.
    fn sources_of(path: &Path) -> Option<Vec<u8>> {
        let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
        decoder.exif_metadata().ok()?
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::{self, File}, path::Path, time::{Duration, SystemTime}};

    use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, Rgba, RgbaImage, metadata::Orientation};
    use tempfile::TempDir;

    use super::CoverGrid;

    const RED: Rgb<u8> = Rgb([220, 20, 20]);
    const GREEN: Rgb<u8> = Rgb([20, 220, 20]);
    const BLUE: Rgb<u8> = Rgb([20, 20, 220]);
    const BACKGROUND: Rgb<u8> = Rgb([0x16, 0x17, 0x1e]);

    struct Fixture {
        library: TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Fixture { library: TempDir::new().unwrap() }
        }

        fn image(&self, path: &str, width: u32, height: u32, colour: Rgb<u8>) -> &Self {
            let path = self.library.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            RgbImage::from_pixel(width, height, colour).save(path).unwrap();
            self
        }

        fn output(&self) -> std::path::PathBuf {
            self.library.path().join(".music-player/playlists/Mix.generated.jpg")
        }

        fn write(&self, images: &[&str]) -> bool {
            CoverGrid::new(images).write(self.library.path(), &self.output()).unwrap()
        }

        fn made(&self) -> RgbImage {
            ImageReader::open(self.output()).unwrap().decode().unwrap().to_rgb8()
        }
    }

    /// Whether two colours are near enough, as JPEGs aren't exact.
    fn near(found: Rgb<u8>, expected: Rgb<u8>) -> bool {
        found.0.iter().zip(expected.0).all(|(found, expected)| found.abs_diff(expected) < 12)
    }

    /// The colour at the centre of each cell, left to right then top to bottom.
    fn cells(image: &RgbImage) -> [Rgb<u8>; 4] {
        let (quarter, three) = (CoverGrid::SIZE / 4, CoverGrid::SIZE * 3 / 4);
        [(quarter, quarter), (three, quarter), (quarter, three), (three, three)]
            .map(|(x, y)| *image.get_pixel(x, y))
    }

    fn assert_cells(image: &RgbImage, expected: [Rgb<u8>; 4]) {
        let found = cells(image);
        for (found, expected) in found.iter().zip(expected) {
            assert!(near(*found, expected), "{found:?} isn't {expected:?}, in {:?}", cells(image));
        }
    }

    #[test]
    fn only_the_first_four_distinct_images_are_kept() {
        let grid = CoverGrid::new(["A/cover.jpg", "B/cover.jpg", "A/cover.jpg", "C/cover.jpg", "D/cover.jpg", "E/cover.jpg"]);
        let images: Vec<&str> = grid.images().iter().map(|path| path.to_str().unwrap()).collect();
        assert_eq!(images, ["A/cover.jpg", "B/cover.jpg", "C/cover.jpg", "D/cover.jpg"]);
        assert!(CoverGrid::new(Vec::<&str>::new()).is_empty());
    }

    #[test]
    fn four_images_fill_the_grid_in_order() {
        let fixture = Fixture::new();
        fixture.image("A/cover.jpg", 500, 500, RED)
            .image("B/cover.png", 500, 500, GREEN)
            .image("C/cover.jpg", 500, 500, BLUE)
            .image("D/mug.jpg", 500, 500, GREEN);
        assert!(fixture.write(&["A/cover.jpg", "B/cover.png", "C/cover.jpg", "D/mug.jpg"]));
        let made = fixture.made();
        assert_eq!(made.dimensions(), (CoverGrid::SIZE, CoverGrid::SIZE));
        assert_cells(&made, [RED, GREEN, BLUE, GREEN]);
    }

    #[test]
    fn one_image_fills_it_alone() {
        let fixture = Fixture::new();
        fixture.image("A/cover.jpg", 300, 300, RED);
        fixture.write(&["A/cover.jpg"]);
        assert_cells(&fixture.made(), [RED; 4]);
    }

    #[test]
    fn two_or_three_leave_the_placeholder_in_the_rest() {
        let fixture = Fixture::new();
        fixture.image("A/cover.jpg", 500, 500, RED).image("B/cover.jpg", 500, 500, BLUE);
        fixture.write(&["A/cover.jpg", "B/cover.jpg"]);
        assert_cells(&fixture.made(), [RED, BLUE, BACKGROUND, BACKGROUND]);
        fixture.write(&["A/cover.jpg", "B/cover.jpg", "A/cover.jpg", "A/missing.jpg"]);
        // The missing image is left out.
        assert_cells(&fixture.made(), [RED, BLUE, BACKGROUND, BACKGROUND]);
    }

    #[test]
    fn images_that_arent_square_are_cropped_from_their_centre() {
        let fixture = Fixture::new();
        // Red at the sides, with green in the middle third.
        let mut wide = RgbImage::from_pixel(900, 300, RED);
        for x in 300..600 {
            for y in 0..300 {
                wide.put_pixel(x, y, GREEN);
            }
        }
        let path = fixture.library.path().join("A/cover.png");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        wide.save(&path).unwrap();
        fixture.write(&["A/cover.png"]);
        let made = fixture.made();
        for x in [10, CoverGrid::SIZE / 2, CoverGrid::SIZE - 10] {
            assert!(near(*made.get_pixel(x, CoverGrid::SIZE / 2), GREEN), "at {x}");
        }
    }

    #[test]
    fn transparency_shows_the_background() {
        let fixture = Fixture::new();
        let path = fixture.library.path().join("A/cover.png");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        RgbaImage::from_pixel(400, 400, Rgba([255, 255, 255, 0])).save(&path).unwrap();
        fixture.write(&["A/cover.png"]);
        assert_cells(&fixture.made(), [BACKGROUND; 4]);
    }

    #[test]
    fn it_is_only_made_again_when_its_images_change() {
        let fixture = Fixture::new();
        fixture.image("A/cover.jpg", 500, 500, RED).image("B/cover.jpg", 500, 500, BLUE);
        assert!(fixture.write(&["A/cover.jpg", "B/cover.jpg"]));
        let modified = || fs::metadata(fixture.output()).unwrap().modified().unwrap();
        let made: SystemTime = modified();

        assert!(!fixture.write(&["A/cover.jpg", "B/cover.jpg"]));
        assert_eq!(modified(), made);
        assert!(fixture.write(&["B/cover.jpg", "A/cover.jpg"]));
        assert_cells(&fixture.made(), [BLUE, RED, BACKGROUND, BACKGROUND]);
        assert!(fixture.write(&["B/cover.jpg"]));
    }

    #[test]
    fn it_is_made_again_when_an_image_is_replaced() {
        let fixture = Fixture::new();
        let images = ["A/cover.png", "B/cover.png"];
        fixture.image("A/cover.png", 500, 500, RED);
        assert!(fixture.write(&images));
        assert_cells(&fixture.made(), [RED; 4]);

        // One that was missing appears.
        fixture.image("B/cover.png", 500, 500, BLUE);
        assert!(fixture.write(&images));
        assert_cells(&fixture.made(), [RED, BLUE, BACKGROUND, BACKGROUND]);

        // Another takes its place, which is older than the image made.
        fixture.image("A/cover.png", 400, 400, GREEN);
        File::options().write(true).open(fixture.library.path().join("A/cover.png")).unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(60)).unwrap();
        assert!(fixture.write(&images));
        assert_cells(&fixture.made(), [GREEN, BLUE, BACKGROUND, BACKGROUND]);
        assert!(!fixture.write(&images));
    }

    #[test]
    fn its_images_are_in_a_valid_exif_description() {
        let fixture = Fixture::new();
        fixture.image("A.jpg", 100, 100, RED).image("Sigur Rós/( )/cover.jpg", 100, 100, BLUE);
        for images in [&["A.jpg"][..], &["A.jpg", "Sigur Rós/( )/cover.jpg"]] {
            fixture.write(images);
            let mut decoder = ImageReader::open(fixture.output()).unwrap()
                .with_guessed_format().unwrap().into_decoder().unwrap();
            assert_eq!(decoder.orientation().unwrap(), Orientation::NoTransforms);
            let exif = decoder.exif_metadata().unwrap().unwrap();
            let lines: Vec<String> = images.iter()
                .map(|image| {
                    let metadata = fs::metadata(fixture.library.path().join(image)).unwrap();
                    let modified = metadata.modified().unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap();
                    format!("{image}\t{}\t{}", modified.as_nanos(), metadata.len())
                })
                .collect();
            let text = lines.join("\n");
            assert_eq!(&exif[..8], b"II*\0\x08\0\0\0");
            // One entry: ImageDescription, ASCII, its length with the NUL, then its offset.
            assert_eq!(&exif[8..14], [1, 0, 0x0e, 0x01, 2, 0]);
            assert_eq!(exif[14..18], u32::try_from(text.len() + 1).unwrap().to_le_bytes());
            assert_eq!(&exif[18..26], [26, 0, 0, 0, 0, 0, 0, 0]);
            assert_eq!(&exif[26..], [text.as_bytes(), b"\0"].concat());
            assert!(!fixture.write(images));
        }
    }

    #[test]
    fn short_descriptions_are_kept_in_place_of_their_offset() {
        let exif = CoverGrid::exif("a/b");
        assert_eq!(exif.len(), 26);
        assert_eq!(&exif[14..], [4, 0, 0, 0, b'a', b'/', b'b', 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_file_that_isnt_one_it_made_is_replaced() {
        let fixture = Fixture::new();
        fixture.image("A/cover.jpg", 500, 500, RED);
        fs::create_dir_all(fixture.output().parent().unwrap()).unwrap();
        DynamicImage::ImageRgb8(RgbImage::from_pixel(10, 10, BLUE)).save(fixture.output()).unwrap();
        assert!(fixture.write(&["A/cover.jpg"]));
        fs::write(fixture.output(), b"not an image").unwrap();
        assert!(fixture.write(&["A/cover.jpg"]));
        assert_cells(&fixture.made(), [RED; 4]);
    }

    #[test]
    fn nothing_is_left_beside_it() {
        let fixture = Fixture::new();
        fixture.image("A/cover.jpg", 500, 500, RED);
        fixture.write(&["A/cover.jpg"]);
        let dir = fixture.output().parent().unwrap().to_path_buf();
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left, [Path::new("Mix.generated.jpg").as_os_str()]);
    }
}
