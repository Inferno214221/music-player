use std::sync::Arc;

use diesel::prelude::*;

use super::{AlbumDir, ArcPath, ArtistDir, Date};
use crate::library::schema;

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable)]
#[diesel(table_name = schema::album)]
pub struct Album {
    pub(crate) album_dir: AlbumDir,
    pub(crate) artist_dir: ArtistDir,
    pub(crate) title: Arc<str>,
    pub(crate) original_date: Option<Date>,
    pub(crate) date: Option<Date>,
    pub(crate) media: Option<Arc<str>>,
    pub(crate) cover: Option<ArcPath>,
    pub(crate) background: Option<ArcPath>,
    pub(crate) track_count: i32,
}

impl Album {
    pub fn dir(&self) -> &AlbumDir {
        &self.album_dir
    }

    pub fn artist_dir(&self) -> &ArtistDir {
        &self.artist_dir
    }

    pub fn title(&self) -> &Arc<str> {
        &self.title
    }

    /// The date of this release.
    pub fn date(&self) -> Option<Date> {
        self.date
    }

    /// The date of the original release, else of this one.
    pub fn original_date(&self) -> Option<Date> {
        self.original_date.or(self.date)
    }

    pub fn media(&self) -> Option<&Arc<str>> {
        self.media.as_ref()
    }

    pub fn cover(&self) -> Option<&ArcPath> {
        self.cover.as_ref()
    }

    /// Where the album's video cover is, if it has one, which isn't known until it's read.
    pub fn video_cover(&self) -> ArcPath {
        self.album_dir.as_path().join("cover.mp4").into()
    }

    /// The album's own background, which its page shows in place of the artist's.
    pub fn background(&self) -> Option<&ArcPath> {
        self.background.as_ref()
    }

    /// The number of tracks in the default tracklist, or of every track if there isn't one.
    pub fn track_count(&self) -> u32 {
        // Never negative, as the schema checks.
        self.track_count.try_into().unwrap_or_default()
    }
}

#[derive(Debug, Insertable)]
#[diesel(table_name = schema::album_type)]
pub(crate) struct AlbumType<'a> {
    pub album_dir: &'a AlbumDir,
    pub release_type: &'a Arc<str>,
}
