use diesel::prelude::*;

use super::{AlbumDir, ArcStr, ArtistDir, Duration, OptionU16, TrackPath};
use crate::library::schema;

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable)]
#[diesel(table_name = schema::track)]
pub struct Track {
    pub(crate) track_path: TrackPath,
    pub(crate) album_dir: AlbumDir,
    pub(crate) artist_dir: ArtistDir,
    pub(crate) title: ArcStr,
    pub(crate) artist_text: ArcStr,
    pub(crate) disc_number: OptionU16,
    pub(crate) track_number: OptionU16,
    pub(crate) duration_ms: Duration,
}

impl Track {
    pub fn path(&self) -> &TrackPath {
        &self.track_path
    }

    pub fn album_dir(&self) -> &AlbumDir {
        &self.album_dir
    }

    pub fn artist_dir(&self) -> &ArtistDir {
        &self.artist_dir
    }

    pub fn title(&self) -> &ArcStr {
        &self.title
    }

    /// The artist as displayed, which can differ from the album's.
    pub fn artist_text(&self) -> &ArcStr {
        &self.artist_text
    }

    pub fn disc_number(&self) -> Option<u16> {
        *self.disc_number
    }

    /// Can be 0, for hidden tracks.
    pub fn track_number(&self) -> Option<u16> {
        *self.track_number
    }

    pub fn duration(&self) -> Duration {
        self.duration_ms
    }
}

#[derive(Debug, Insertable)]
#[diesel(table_name = schema::track_artist)]
pub(crate) struct TrackArtist<'a> {
    pub track_path: &'a TrackPath,
    pub name: &'a ArcStr,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = schema::track_performer)]
pub(crate) struct TrackPerformer<'a> {
    pub track_path: &'a TrackPath,
    pub name: &'a ArcStr,
}
