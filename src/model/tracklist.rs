use std::sync::Arc;

use diesel::prelude::*;

use super::{AlbumDir, TrackPath, TracklistPath};
use crate::library::schema;

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable)]
#[diesel(table_name = schema::tracklist)]
pub struct Tracklist {
    pub(crate) tracklist_path: TracklistPath,
    pub(crate) album_dir: AlbumDir,
    pub(crate) name: Arc<str>,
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

    pub fn name(&self) -> &Arc<str> {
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

/// An album's tracklists, as its page shows them: the default under the name of the tracklist that
/// it is the same as, if any, and the others, without that one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumTracklists {
    default_name: Option<Arc<str>>,
    alternates: Vec<Tracklist>,
}

impl AlbumTracklists {
    pub fn new(tracklists: Vec<Tracklist>) -> Self {
        let (defaults, mut alternates): (Vec<_>, Vec<_>) =
            tracklists.into_iter().partition(Tracklist::is_default);
        let default_name = defaults.first()
            .and_then(Tracklist::same_as)
            .and_then(|same_as| alternates.iter().position(|other| other.path() == same_as))
            .map(|index| alternates.remove(index).name);
        AlbumTracklists { default_name, alternates }
    }

    /// The name of the tracklist that the default is the same as, if any.
    pub fn default_name(&self) -> Option<&Arc<str>> {
        self.default_name.as_ref()
    }

    /// Every tracklist except the default, and the one that it is the same as.
    pub fn alternates(&self) -> &[Tracklist] {
        &self.alternates
    }
}

#[derive(Debug, Insertable)]
#[diesel(table_name = schema::tracklist_track)]
pub(crate) struct TracklistTrack<'a> {
    pub tracklist_path: &'a TracklistPath,
    pub position: i32,
    pub track_path: &'a TrackPath,
}

#[cfg(test)]
mod tests {
    use super::{AlbumTracklists, Tracklist};

    fn tracklist(name: &str, is_default: bool, same_as: Option<&str>) -> Tracklist {
        Tracklist {
            tracklist_path: format!("A/X/{name}.m3u").as_str().into(),
            album_dir: "A/X".into(),
            name: name.into(),
            is_default,
            same_as: same_as.map(|name| format!("A/X/{name}.m3u").as_str().into()),
        }
    }

    fn names(tracklists: &AlbumTracklists) -> (Option<&str>, Vec<&str>) {
        let alternates = tracklists.alternates().iter().map(|t| t.name().as_ref()).collect();
        (tracklists.default_name().map(|name| name.as_ref()), alternates)
    }

    #[test]
    fn names_the_default_after_its_match_and_hides_the_match() {
        let tracklists = AlbumTracklists::new(vec![
            tracklist("X", true, Some("B")),
            tracklist("A", false, None),
            tracklist("B", false, None),
        ]);
        assert_eq!(names(&tracklists), (Some("B"), vec!["A"]));
    }

    #[test]
    fn keeps_every_alternate_without_a_match() {
        let tracklists = AlbumTracklists::new(vec![tracklist("X", true, None), tracklist("A", false, None)]);
        assert_eq!(names(&tracklists), (None, vec!["A"]));
        assert_eq!(names(&AlbumTracklists::new(vec![tracklist("A", false, None)])), (None, vec!["A"]));
    }
}
