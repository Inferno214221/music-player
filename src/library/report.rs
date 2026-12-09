use std::{collections::BTreeMap, fmt::{self, Display, Formatter}, io, path::PathBuf};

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

/// What a problem is about, which problems are grouped by. Albums come first, then artists, then
/// the rest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Album(AlbumDir),
    Artist(ArtistDir),
    /// Anything about no single album or artist, such as a misplaced file.
    Other,
}

impl Problem {
    pub fn subject(&self) -> Subject {
        match self {
            Problem::Tags { track, .. } | Problem::Ignored { track, .. } => {
                Subject::Album(track.album())
            },
            Problem::NoTracks { album }
            | Problem::AlbumDisagrees { album, .. }
            | Problem::NoDefaultTracklist { album } => Subject::Album(album.clone()),
            Problem::UnresolvedEntry { tracklist, .. } => Subject::Album(tracklist.album()),
            Problem::ArtistDisagrees { artist, .. } => Subject::Artist(artist.clone()),
            Problem::Unreadable { .. }
            | Problem::NotUtf8 { .. }
            | Problem::Misplaced { .. }
            | Problem::SameAlbum { .. } => Subject::Other,
        }
    }

    /// The problem, without its subject's path, to be listed under it. Those that don't start with
    /// a file's name are in sentence case.
    pub fn detail(&self) -> String {
        match self {
            Problem::Tags { track, error } => {
                format!("{}: skipped, because of its tags: {error}", track.file_name())
            },
            Problem::Ignored { track, tag } => format!("{}: {tag}", track.file_name()),
            Problem::NoTracks { .. } => "Has no tracks".to_owned(),
            Problem::AlbumDisagrees { track, what, used, found, .. } => format!(
                "{} disagrees on the album's {what}, {found} instead of {used}",
                track.file_name(),
            ),
            Problem::ArtistDisagrees { track, what, used, found, .. } => format!(
                "{} disagrees on the artist's {what}, {found} instead of {used}",
                track.within_artist(),
            ),
            Problem::NoDefaultTracklist { .. } => "Has no default tracklist".to_owned(),
            Problem::UnresolvedEntry { tracklist, entry } => {
                format!("{}: skipped an entry that is not a track: {entry}", tracklist.file_name())
            },
            Problem::Unreadable { .. }
            | Problem::NotUtf8 { .. }
            | Problem::Misplaced { .. }
            | Problem::SameAlbum { .. } => self.to_string(),
        }
    }
}

/// A scan's problems about one subject, each without the subject's path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemGroup {
    pub subject: Subject,
    pub details: Vec<String>,
}

impl ProblemGroup {
    /// Groups problems by their subjects, in the subjects' order. Within each, problems keep the
    /// order they were found in.
    pub fn group<'a>(problems: impl IntoIterator<Item = &'a Problem>) -> Vec<ProblemGroup> {
        let mut groups = BTreeMap::<Subject, Vec<String>>::new();
        for problem in problems {
            groups.entry(problem.subject()).or_default().push(problem.detail());
        }
        groups.into_iter().map(|(subject, details)| ProblemGroup { subject, details }).collect()
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Field;

    fn ignored(track: &str) -> Problem {
        Problem::Ignored {
            track: track.into(),
            tag: IgnoredTag { field: Field::Date, values: vec!["May".to_owned()] },
        }
    }

    #[test]
    fn problems_are_grouped_by_album_then_artist_then_the_rest() {
        let problems = [
            Problem::Misplaced { path: "loose.flac".to_owned() },
            ignored("B/Second/02.flac"),
            Problem::ArtistDisagrees {
                artist: "A".into(),
                track: "A/First/01.flac".into(),
                what: "sort name",
                used: "A".into(),
                found: "Other".into(),
            },
            Problem::NoTracks { album: "A/Empty".into() },
            ignored("B/Second/01.flac"),
            Problem::UnresolvedEntry {
                tracklist: "B/Second/Deluxe.m3u".into(),
                entry: "missing.flac".to_owned(),
            },
        ];
        let groups: Vec<_> = ProblemGroup::group(&problems)
            .into_iter()
            .map(|group| (group.subject, group.details))
            .collect();
        assert_eq!(groups, [
            (Subject::Album("A/Empty".into()), vec!["Has no tracks".to_owned()]),
            (Subject::Album("B/Second".into()), vec![
                "02.flac: ignored the DATE tag, with May".to_owned(),
                "01.flac: ignored the DATE tag, with May".to_owned(),
                "Deluxe.m3u: skipped an entry that is not a track: missing.flac".to_owned(),
            ]),
            (Subject::Artist("A".into()), vec![
                "First/01.flac disagrees on the artist's sort name, Other instead of A".to_owned(),
            ]),
            (Subject::Other, vec![
                "loose.flac: skipped, because it is not in Artist/Album/file".to_owned(),
            ]),
        ]);
    }
}
