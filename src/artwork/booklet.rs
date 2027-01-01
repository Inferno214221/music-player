//! Finds images of songs' pages in their albums' booklets.

use std::{fs, path::Path, time::UNIX_EPOCH};

use crate::model::{ArcPath, TrackPath};

/// The image of a song's page in the booklet, which is beside the song, with the same name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookletPage {
    /// Relative to the library's root.
    pub path: ArcPath,
    /// Differs once the image is changed.
    pub version: u64,
}

impl BookletPage {
    /// The first that exists is used.
    const EXTENSIONS: [&str; 2] = ["jpg", "png"];

    /// Finds the booklet page of a track in the library at `root`, if it has one.
    pub fn find(root: &Path, track: &TrackPath) -> Option<Self> {
        Self::EXTENSIONS.into_iter().find_map(|extension| {
            let path = track.as_path().with_extension(extension);
            let metadata = fs::metadata(root.join(&path)).ok().filter(fs::Metadata::is_file)?;
            // An image without a usable time is still shown.
            let version = metadata.modified().ok()
                .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |modified| modified.as_nanos() as u64);
            Some(BookletPage { path: path.into(), version })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::{self, File}, path::Path, time::{Duration, UNIX_EPOCH}};

    use super::BookletPage;
    use crate::{fixture::Fixture, model::ArcPath};

    fn find(fixture: &Fixture, track: &str) -> Option<ArcPath> {
        BookletPage::find(fixture.music.path(), &track.into()).map(|page| page.path)
    }

    #[test]
    fn finds_the_image_beside_the_track() {
        let fixture = Fixture::new();
        fixture.write("Artist/Album/01. A.jpg", "")
            .write("Artist/Album/02 - B.png", "")
            .write("Artist/Album/03 - C.png", "")
            .write("Artist/Album/03 - C.jpg", "")
            .write("Artist/Album/04 - D.webp", "")
            .write("Artist/Album/cover.jpg", "");
        fs::create_dir(fixture.music.path().join("Artist/Album/05 - E.jpg")).unwrap();

        for (track, page) in [
            ("Artist/Album/01. A.flac", Some("Artist/Album/01. A.jpg")),
            ("Artist/Album/02 - B.mp3", Some("Artist/Album/02 - B.png")),
            // With both, the JPG is used.
            ("Artist/Album/03 - C.flac", Some("Artist/Album/03 - C.jpg")),
            // Not a kind of image that booklet pages are.
            ("Artist/Album/04 - D.flac", None),
            // A directory.
            ("Artist/Album/05 - E.flac", None),
            // Only the name up to its last dot is the same.
            ("Artist/Album/01.flac", None),
            ("Artist/Album/06 - F.flac", None),
        ] {
            assert_eq!(find(&fixture, track).as_deref(), page.map(Path::new), "{track}");
        }
    }

    #[test]
    fn has_another_version_once_changed() {
        let fixture = Fixture::new();
        fixture.write("Artist/Album/01 - A.jpg", "");
        let root = fixture.music.path();
        let version_at = |seconds| {
            let image = File::options().write(true).open(root.join("Artist/Album/01 - A.jpg")).unwrap();
            image.set_modified(UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
            BookletPage::find(root, &"Artist/Album/01 - A.flac".into()).unwrap().version
        };
        assert_eq!(version_at(60), version_at(60));
        assert_ne!(version_at(60), version_at(61));
    }
}
