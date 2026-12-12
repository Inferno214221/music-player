//! The current track's cover, which is either the one in its album's directory or the one embedded
//! in the track. They may differ.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{self, Path},
    sync::Arc,
};

use lofty::{file::TaggedFileExt, picture::{Picture, PictureType}};

use crate::{app_data::AppDir, model::{self, TrackPath}, player::PlayerState, util};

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

    /// The covers to try for the current track, in order, or `None` without a library open.
    pub fn candidates_for(self, state: &PlayerState) -> Option<CoverCandidates> {
        let root = Arc::clone(state.root.as_ref()?);
        let track = state.current_track();
        let files =
            self.candidates(track.and_then(|track| track.album().cover()), track.map(|track| track.path()));
        Some(CoverCandidates { root, files })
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

/// The covers to try for the current track, in order, from the library that they're in. Two
/// libraries can have files at the same paths, so the root is compared too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverCandidates {
    /// Absolute, as a file's URL needs one.
    pub root: Arc<Path>,
    pub files: Vec<CoverFile>,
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

/// Gives covers by URL, such as to MPRIS, which needs a file even for an embedded cover. Embedded
/// covers are written to a directory of their own in the app's directory, which only keeps the
/// latest. Cheap to clone.
#[derive(Debug, Clone)]
pub struct CoverCache {
    /// An absolute path, as a file's URL needs one.
    dir: Arc<Path>,
}

impl CoverCache {
    pub fn new(app_dir: &AppDir) -> Self {
        let dir = app_dir.path().join("covers");
        // Unlike canonicalising, this doesn't follow symlinks.
        CoverCache { dir: path::absolute(&dir).unwrap_or(dir).into() }
    }

    /// The URL of the first of `candidates` that there is. An embedded cover that can't be written is
    /// skipped, and printed.
    pub fn url(&self, candidates: &CoverCandidates) -> Option<String> {
        candidates.files.iter().find_map(|candidate| match candidate {
            CoverFile::Directory(path) => {
                let path = candidates.root.join(&**path);
                path.exists().then(|| util::file_url(&path))
            },
            CoverFile::Embedded(track) => {
                let track = candidates.root.join(track.as_path());
                let cover = EmbeddedCover::read(&track)?;
                self.write(&track, &cover.data)
                    .inspect_err(|error| eprintln!("can't keep {}: {error}", candidate.describe()))
                    .ok()
            },
        })
    }

    /// Writes the embedded cover of the track at `track`, removing any written before, and gives its
    /// URL. It's named after the track, so that something that keeps images by their URLs shows the
    /// new one.
    fn write(&self, track: &Path, data: &[u8]) -> io::Result<String> {
        match fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {},
        }
        fs::create_dir_all(&self.dir)?;
        let extension = image::guess_format(data).ok()
            .and_then(|format| format.extensions_str().first().copied())
            .unwrap_or("img");
        let mut hasher = DefaultHasher::new();
        track.hash(&mut hasher);
        let path = self.dir.join(format!("{:016x}.{extension}", hasher.finish()));
        fs::write(&path, data)?;
        Ok(util::file_url(&path))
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
    use std::{fs, path::{Path, PathBuf}, slice, sync::Arc};

    use lofty::picture::{MimeType, Picture, PictureType};

    use super::{CoverCache, CoverCandidates, CoverFile, CoverSource, EmbeddedCover};
    use crate::{app_data::AppDir, fixture::Fixture, model::TrackPath, player::PlayerState, util};

    #[test]
    fn only_the_latest_embedded_cover_is_kept() {
        let data = tempfile::tempdir().unwrap();
        let cache = CoverCache::new(&AppDir::new(data.path()).unwrap());
        // A PNG's signature, so that it's named as one.
        let png = b"\x89PNG\r\n\x1a\n";
        let first = cache.write(&PathBuf::from("/music/A/X/1.flac"), png).unwrap();
        let second = cache.write(&PathBuf::from("/music/A/X/2.flac"), png).unwrap();
        assert_ne!(first, second);
        assert!(second.ends_with(".png"));
        let kept: Vec<_> = fs::read_dir(data.path().join("covers")).unwrap().collect();
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn directory_covers_are_given_where_they_are() {
        let (library, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(library.path().join("A/X")).unwrap();
        fs::write(library.path().join("A/X/cover.jpg"), "").unwrap();
        let cache = CoverCache::new(&AppDir::new(data.path()).unwrap());
        let cover = CoverFile::Directory(PathBuf::from("A/X/cover.jpg").into());
        let missing = CoverFile::Directory(PathBuf::from("B/Y/cover.jpg").into());
        let candidates = CoverCandidates { root: library.path().into(), files: vec![missing, cover] };
        assert_eq!(
            cache.url(&candidates),
            Some(util::file_url(&library.path().join("A/X/cover.jpg"))),
        );
        assert!(!data.path().join("covers").exists());
    }

    #[test]
    fn the_chosen_cover_is_tried_first() {
        let directory = PathBuf::from("A/X/cover.jpg").into();
        let track = TrackPath::from("A/X/1.flac");
        let (from_directory, embedded) = (CoverFile::Directory(directory), CoverFile::Embedded(track.clone()));
        let CoverFile::Directory(path) = &from_directory else { unreachable!() };

        // While the directory's is chosen, the track doesn't matter unless it has none.
        assert_eq!(CoverSource::Directory.candidates(Some(path), Some(&track)), slice::from_ref(&from_directory));
        assert_eq!(CoverSource::Directory.candidates(None, Some(&track)), slice::from_ref(&embedded));
        assert_eq!(
            CoverSource::Embedded.candidates(Some(path), Some(&track)),
            [embedded.clone(), from_directory.clone()],
        );
        assert_eq!(CoverSource::Embedded.candidates(None, Some(&track)), [embedded]);
        assert_eq!(CoverSource::Embedded.candidates(None, None), []);
    }

    #[test]
    fn candidates_come_from_the_library_that_is_open() {
        assert_eq!(CoverSource::Directory.candidates_for(&PlayerState::default()), None);
        let root: Arc<Path> = Path::new("/music").into();
        let state = PlayerState { root: Some(Arc::clone(&root)), ..PlayerState::default() };
        assert_eq!(
            CoverSource::Directory.candidates_for(&state),
            Some(CoverCandidates { root, files: Vec::new() }),
        );
    }

    #[test]
    fn wavs_have_embedded_covers_in_their_id3v2_chunk() {
        let fixture = Fixture::new();
        let png = b"\x89PNG\r\n\x1a\n".to_vec();
        fixture.wav_track("A/X/1.wav", |tag| {
            let picture = Picture::unchecked(png.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build();
            tag.push_picture(picture);
        });
        let cover = EmbeddedCover::read(&fixture.music.path().join("A/X/1.wav")).unwrap();
        assert_eq!((cover.data, cover.mime.as_deref()), (png, Some("image/png")));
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
