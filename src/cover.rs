//! The current track's cover, which is either the one in its album's directory or the one embedded
//! in the track. They may differ.

use std::{fs, path::Path};

use lofty::{file::TaggedFileExt, picture::{Picture, PictureType}};

use crate::{model::{self, TrackPath}, player::PlayerState};

/// Which cover is shown for the current track. Without it, the other is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CoverSource {
    /// The album directory's cover.
    #[default]
    Directory,
    /// The cover embedded in the track.
    Embedded,
}

impl CoverSource {
    /// Its name, as it is saved.
    pub fn name(self) -> &'static str {
        match self {
            CoverSource::Directory => "directory",
            CoverSource::Embedded => "embedded",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "directory" => Some(CoverSource::Directory),
            "embedded" => Some(CoverSource::Embedded),
            _ => None,
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            CoverSource::Directory => CoverSource::Embedded,
            CoverSource::Embedded => CoverSource::Directory,
        }
    }

    /// The covers to try for the current track, in order.
    pub fn candidates_for(self, state: &PlayerState) -> Vec<CoverFile> {
        let track = state.current_track();
        self.candidates(track.and_then(|track| track.album().cover()), track.map(|track| track.path()))
    }

    /// The covers to try for a track at `track`, whose album's directory has the cover at
    /// `directory`, in order. While the directory's is chosen and there is one, it's the only one,
    /// so that they don't change with each track of the album.
    fn candidates(self, directory: Option<&model::PathBuf>, track: Option<&TrackPath>) -> Vec<CoverFile> {
        let directory = directory.cloned().map(CoverFile::Directory);
        let embedded = track.cloned().map(CoverFile::Embedded);
        match self {
            CoverSource::Directory => directory.or(embedded).into_iter().collect(),
            CoverSource::Embedded => embedded.into_iter().chain(directory).collect(),
        }
    }
}

/// A cover that may be shown for the current track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverFile {
    /// The cover in the album's directory, relative to the library's root.
    Directory(model::PathBuf),
    /// The cover embedded in the track.
    Embedded(TrackPath),
}

impl CoverFile {
    /// The image, from the library at `root`. `None` if there isn't one or it can't be read.
    pub fn read(&self, root: &Path) -> Option<Vec<u8>> {
        match self {
            CoverFile::Directory(path) => fs::read(root.join(&**path)).ok(),
            CoverFile::Embedded(track) => EmbeddedCover::read(&root.join(track.as_path())).map(|cover| cover.data),
        }
    }

    /// What it's called in messages.
    pub fn describe(&self) -> String {
        match self {
            CoverFile::Directory(path) => path.display().to_string(),
            CoverFile::Embedded(track) => format!("the cover embedded in {}", track.as_path().display()),
        }
    }
}

/// An image embedded in a track.
#[derive(Debug)]
pub struct EmbeddedCover {
    pub data: Vec<u8>,
    /// Its MIME type, if the track says.
    pub mime: Option<String>,
}

impl EmbeddedCover {
    /// The front cover embedded in the track at `path`, or else its first image. `None` if it has
    /// none, or can't be read.
    pub fn read(path: &Path) -> Option<Self> {
        let file = lofty::read_from_path(path).ok()?;
        let pictures = || file.tags().iter().flat_map(|tag| tag.pictures());
        let picture = pictures()
            .find(|picture| picture.pic_type() == PictureType::CoverFront)
            .or_else(|| pictures().next())?;
        Some(Self::from_picture(picture))
    }

    fn from_picture(picture: &Picture) -> Self {
        EmbeddedCover {
            data: picture.data().to_vec(),
            mime: picture.mime_type().map(|mime| mime.as_str().to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{CoverFile, CoverSource};
    use crate::model::TrackPath;

    #[test]
    fn the_chosen_cover_is_tried_first() {
        let directory = PathBuf::from("A/X/cover.jpg").into();
        let track = TrackPath::from("A/X/1.flac");
        let (from_directory, embedded) = (CoverFile::Directory(directory), CoverFile::Embedded(track.clone()));
        let CoverFile::Directory(path) = &from_directory else { unreachable!() };

        // While the directory's is chosen, the track doesn't matter unless it has none.
        assert_eq!(CoverSource::Directory.candidates(Some(path), Some(&track)), [from_directory.clone()]);
        assert_eq!(CoverSource::Directory.candidates(None, Some(&track)), [embedded.clone()]);
        assert_eq!(
            CoverSource::Embedded.candidates(Some(path), Some(&track)),
            [embedded.clone(), from_directory.clone()],
        );
        assert_eq!(CoverSource::Embedded.candidates(None, Some(&track)), [embedded]);
        assert_eq!(CoverSource::Embedded.candidates(None, None), []);
    }

    #[test]
    fn sources_round_trip_by_name() {
        for source in [CoverSource::Directory, CoverSource::Embedded] {
            assert_eq!(CoverSource::from_name(source.name()), Some(source));
            assert_ne!(source.toggled(), source);
            assert_eq!(source.toggled().toggled(), source);
        }
        assert_eq!(CoverSource::from_name("album"), None);
    }
}
