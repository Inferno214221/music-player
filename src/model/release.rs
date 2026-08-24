use std::{cmp::Ordering, fs::File, path::Path};

use diesel::{HasQuery, associations::{Associations, Identifiable}, deserialize::QueryableByName};

use crate::model::{artist::AlbumArtist, date::Date, new_types::{ArcStr, OptionU16Wrapper, PathBuf}, schema};

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Identifiable, Associations, QueryableByName)]
#[diesel(table_name = schema::release)]
#[diesel(primary_key(title, artist))]
#[diesel(belongs_to(AlbumArtist, foreign_key = artist))]
pub struct Release {
    title: ArcStr,
    artist: ArcStr,
    dir: PathBuf,

    og_date: Option<Date>,
    date: Option<Date>,
    rel_type: Option<ArcStr>,
    media: Option<ArcStr>,

    #[diesel(deserialize_as = OptionU16Wrapper)]
    track_count: Option<u16>,
    #[diesel(deserialize_as = OptionU16Wrapper)]
    disc_count: Option<u16>,
    mb_id: Option<ArcStr>,

    // tracklists: Vec<Tracklist>,
}

impl Release {
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    // pub fn tracklists(&self) -> impl Iterator<Item = &Tracklist> {
    //     self.tracklists.iter()
    // }

    pub fn cover(&self) -> Option<File> {
        File::open(self.dir.join("cover.jpg")).ok()
    }
}

impl PartialOrd for Release {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Release {
    fn cmp(&self, other: &Self) -> Ordering {
        self.artist.cmp(&other.artist)
            .then(self.og_date.cmp(&other.og_date))
            .then(self.date.cmp(&other.date))
            .then(self.title.cmp(&other.title))
            .then(self.rel_type.cmp(&other.rel_type))
            .then(self.media.cmp(&other.media))
            .then(self.disc_count.cmp(&other.disc_count))
            .then(self.track_count.cmp(&other.track_count))
            .then(self.dir.cmp(&other.dir))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}