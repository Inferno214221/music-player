//! A library for tests, in temporary directories.

use std::fs;

use tempfile::TempDir;

use crate::{app_data::AppDir, library::{Library, ScanReport}};

/// A FLAC with only STREAMINFO and Vorbis comments, which is enough for the scanner.
struct Flac<'a>(&'a [(&'a str, &'a str)]);

impl Flac<'_> {
    fn bytes(&self) -> Vec<u8> {
        // Starts with an empty vendor.
        let mut body = vec![0; 4];
        body.extend((self.0.len() as u32).to_le_bytes());
        for (key, value) in self.0 {
            let text = format!("{key}={value}");
            body.extend((text.len() as u32).to_le_bytes());
            body.extend(text.as_bytes());
        }

        let mut flac = b"fLaC\x00\x00\x00\x22".to_vec();
        flac.extend(4096_u16.to_be_bytes());
        flac.extend(4096_u16.to_be_bytes());
        flac.extend([0; 6]);
        // 44.1 kHz, 2 channels, 16 bits and 88200 samples, which is 2 seconds.
        let info = (44_100_u64 << 44) | (1 << 41) | (15 << 36) | 88_200;
        flac.extend(info.to_be_bytes());
        flac.extend([0; 16]);
        flac.push(0x84);
        flac.extend(&(body.len() as u32).to_be_bytes()[1..]);
        flac.extend(body);
        flac
    }
}

pub struct Fixture {
    pub music: TempDir,
    /// Outside the library, for tests' own files.
    pub data: TempDir,
    pub app: TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        Fixture {
            music: TempDir::new().unwrap(),
            data: TempDir::new().unwrap(),
            app: TempDir::new().unwrap(),
        }
    }

    /// The app's own directory, shared between libraries.
    pub fn app_dir(&self) -> AppDir {
        AppDir::new(self.app.path()).unwrap()
    }

    pub fn write(&self, path: &str, contents: impl AsRef<[u8]>) -> &Self {
        let path = self.music.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        self
    }

    /// Writes a FLAC, with `extra` replacing any of the usual tags that have the same key.
    pub fn track(&self, path: &str, extra: &[(&str, &str)]) -> &Self {
        let usual = [
            ("TITLE", "Title"), ("ALBUM", "Album"), ("ALBUMARTIST", "Artist"), ("ARTIST", "Artist"),
        ];
        let mut tags: Vec<_> = usual.into_iter()
            .filter(|(key, _)| !extra.iter().any(|(other, _)| key == other))
            .collect();
        tags.extend(extra);
        self.write(path, Flac(&tags).bytes())
    }

    pub fn open(&self) -> Library {
        Library::open(self.music.path()).unwrap()
    }

    pub fn scan(&self) -> (Library, ScanReport) {
        let mut library = self.open();
        let report = library.rescan().unwrap();
        (library, report)
    }
}
