use std::{fs::File, path::Path};

use diesel::{HasQuery, associations::{Associations, Identifiable}, deserialize::QueryableByName};

use crate::model::{artist::AlbumArtist, date::Date, new_types::{ArcStr, OptionU16Wrapper, PathBuf}, schema};

#[derive(Debug, Clone, HasQuery, Identifiable, Associations, QueryableByName)]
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