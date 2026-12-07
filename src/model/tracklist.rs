use diesel::prelude::*;

use super::{AlbumDir, ArcStr, TrackPath, TracklistPath};
use crate::library::schema;

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable)]
#[diesel(table_name = schema::tracklist)]
pub struct Tracklist {
    pub(crate) tracklist_path: TracklistPath,
    pub(crate) album_dir: AlbumDir,
    pub(crate) name: ArcStr,
    pub(crate) is_default: bool,
    pub(crate) same_as: Option<TracklistPath>,
}

impl Tracklist {
    pub fn path(&self) -> &TracklistPath {
        &self.tracklist_path
    }

    pub fn album_dir(&self) -> &AlbumDir {
        &self.album_dir
    }

    pub fn name(&self) -> &ArcStr {
        &self.name
    }

    pub fn is_default(&self) -> bool {
        self.is_default
    }

    /// For a default, the first other tracklist by name with the same tracks in the same order.
    pub fn same_as(&self) -> Option<&TracklistPath> {
        self.same_as.as_ref()
    }
}

#[derive(Debug, Insertable)]
#[diesel(table_name = schema::tracklist_track)]
pub(crate) struct TracklistTrack<'a> {
    pub tracklist_path: &'a TracklistPath,
    pub position: i32,
    pub track_path: &'a TrackPath,
}
