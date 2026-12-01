use std::{fmt::{self, Display, Formatter}, io, path::PathBuf};

use derive_more::Display;

use super::tags::{IgnoredTag, TagError};
use crate::model::{AlbumDir, ArcStr, ArtistDir, TrackPath, TracklistPath};

/// Something unusual that was found by a scan, which didn't stop it.
#[derive(Debug, Display)]
pub enum Problem {
    #[display("{}: skipped, because it can't be read: {error}", path.display())]
    Unreadable { path: PathBuf, error: io::Error },
    #[display("{}: skipped, because its name is not UTF-8", path.display())]
    NotUtf8 { path: PathBuf },
    #[display("{path}: skipped, because it is not in Artist/Album/file")]
    Misplaced { path: String },
    #[display("{track}: skipped, because of its tags: {error}")]
    Tags { track: TrackPath, error: TagError },
    #[display("{track}: {tag}")]
    Ignored { track: TrackPath, tag: IgnoredTag },

    #[display("{album}: has no tracks")]
    NoTracks { album: AlbumDir },
    #[display("{album}: {track} disagrees on the album's {what}, {found} instead of {used}")]
    AlbumDisagrees {
        album: AlbumDir,
        track: TrackPath,
        what: &'static str,
        used: String,
        found: String,
    },
    #[display("{artist}: {track} disagrees on the artist's {what}, {found} instead of {used}")]
    ArtistDisagrees {
        artist: ArtistDir,
        track: TrackPath,
        what: &'static str,
        used: ArcStr,
        found: ArcStr,
    },
    #[display("{first} and {second}: both are {title} by {artist}, kept as separate albums")]
    SameAlbum { first: AlbumDir, second: AlbumDir, title: ArcStr, artist: ArcStr },

    #[display("{album}: has no default tracklist")]
    NoDefaultTracklist { album: AlbumDir },
    #[display("{tracklist}: skipped an entry that is not a track: {entry}")]
    UnresolvedEntry { tracklist: TracklistPath, entry: String },
}

/// The result of a scan.
#[derive(Debug, Default)]
pub struct ScanReport {
    pub artists: usize,
    pub albums: usize,
    pub tracks: usize,
    pub tracklists: usize,
    pub problems: Vec<Problem>,
}

impl Display for ScanReport {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "{} artists, {} albums, {} tracks, {} tracklists, {} problems",
            self.artists,
            self.albums,
            self.tracks,
            self.tracklists,
            self.problems.len(),
        )?;
        for problem in &self.problems {
            writeln!(f, "  {problem}")?;
        }
        Ok(())
    }
}
