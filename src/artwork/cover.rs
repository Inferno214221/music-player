//! The current track's cover, which is the one in its album's directory, or else the one embedded in
//! the track.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{self, Path},
    sync::Arc,
};

use lofty::{file::TaggedFileExt, picture::{Picture, PictureType}};

use crate::{app_data::AppDir, model::{self, TrackPath}, player::PlayerState, util};

/// Where the current track's cover is, in the library that it's in. Two libraries can have files at
/// the same paths, so the root is compared too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentCover {
    /// Absolute, as a file's URL needs one.
    root: Arc<Path>,
    file: CoverFile,
}

/// A cover that may be shown for the current track.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CoverFile {
    /// The cover in the album's directory, relative to the library's root.
    Directory(model::PathBuf),
    /// The cover embedded in the track, if it has one.
    Embedded(TrackPath),
}

impl CoverFile {
    /// The cover of the track at `track`, whose album's directory has the cover at `directory`. If
    /// there is one, the track doesn't matter, so that it doesn't change with each track of the
    /// album.
    fn new(directory: Option<&model::PathBuf>, track: &TrackPath) -> Self {
        match directory {
            Some(path) => CoverFile::Directory(path.clone()),
            None => CoverFile::Embedded(track.clone()),
        }
    }
}

impl CurrentCover {
    /// The current track's cover, or `None` without a track or a library open.
    pub fn of(state: &PlayerState) -> Option<Self> {
        let (root, track) = (state.root.as_ref()?, state.current_track()?);
        Some(CurrentCover { root: Arc::clone(root), file: CoverFile::new(track.album().cover(), track.path()) })
    }

    /// The image. `None` if there isn't one or it can't be read.
    pub fn read(&self) -> Option<Vec<u8>> {
        match &self.file {
            CoverFile::Directory(path) => fs::read(self.root.join(&**path)).ok(),
            CoverFile::Embedded(track) => {
                EmbeddedCover::read(&self.root.join(track.as_path())).map(|cover| cover.data)
            },
        }
    }

    /// What it's called in messages.
    pub fn describe(&self) -> String {
        match &self.file {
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

    /// The URL of `cover`, if there is one. An embedded cover that can't be written has none, which is
    /// printed.
    pub fn url(&self, cover: &CurrentCover) -> Option<String> {
        match &cover.file {
            CoverFile::Directory(path) => {
                let path = cover.root.join(&**path);
                path.exists().then(|| util::file_url(&path))
            },
            CoverFile::Embedded(track) => {
                let track = cover.root.join(track.as_path());
                let embedded = EmbeddedCover::read(&track)?;
                self.write(&track, &embedded.data)
                    .inspect_err(|error| eprintln!("can't keep {}: {error}", cover.describe()))
                    .ok()
            },
        }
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
    use std::{fs, path::{Path, PathBuf}, sync::Arc};

    use lofty::picture::{MimeType, Picture, PictureType};

    use super::{CoverCache, CoverFile, CurrentCover, EmbeddedCover};
    use crate::{app_data::AppDir, fixture::Fixture, model::TrackPath, player::PlayerState, queue::{Enqueue, Entry, Queue}, util};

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
        let url = |path: &str| {
            let file = CoverFile::Directory(PathBuf::from(path).into());
            cache.url(&CurrentCover { root: library.path().into(), file })
        };
        assert_eq!(url("A/X/cover.jpg"), Some(util::file_url(&library.path().join("A/X/cover.jpg"))));
        assert_eq!(url("B/Y/cover.jpg"), None);
        assert!(!data.path().join("covers").exists());
    }

    #[test]
    fn the_embedded_cover_is_only_used_without_one_in_the_directory() {
        let directory = PathBuf::from("A/X/cover.jpg").into();
        let track = TrackPath::from("A/X/1.flac");
        assert_eq!(CoverFile::new(Some(&directory), &track), CoverFile::Directory(directory));
        assert_eq!(CoverFile::new(None, &track), CoverFile::Embedded(track));
    }

    #[test]
    fn the_current_cover_is_in_the_library_that_is_open() {
        let fixture = Fixture::new();
        fixture.track("A/X/1.flac", &[]).write("A/X/cover.png", Fixture::png()).track("B/Y/1.flac", &[]);
        let (mut library, _) = fixture.scan();
        let root: Arc<Path> = fixture.music.path().into();
        let mut cover = |path: &str| {
            let (entry, _) = Entry::resolve(Enqueue::Track(path.into()), &mut library).unwrap();
            let mut queue = Queue::default();
            queue.push(entry.unwrap());
            CurrentCover::of(&PlayerState { queue: Arc::new(queue), root: Some(Arc::clone(&root)), ..PlayerState::default() })
        };

        let in_directory = cover("A/X/1.flac").unwrap();
        assert_eq!(in_directory.file, CoverFile::Directory(PathBuf::from("A/X/cover.png").into()));
        assert_eq!(in_directory.root, root);
        assert_eq!(in_directory.read(), Some(Fixture::png()));
        // Its album has none, and nor does the track.
        let embedded = cover("B/Y/1.flac").unwrap();
        assert_eq!(embedded.file, CoverFile::Embedded("B/Y/1.flac".into()));
        assert_eq!(embedded.read(), None);

        // Nothing is current.
        assert_eq!(CurrentCover::of(&PlayerState { root: Some(root), ..PlayerState::default() }), None);
        assert_eq!(CurrentCover::of(&PlayerState::default()), None);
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
}
