use std::path::Path;

use diesel::{HasQuery, associations::{Associations, Identifiable}, deserialize::QueryableByName};

use crate::model::{artist::AlbumArtist, new_types::{ArcStr, Duration, OptionU16Wrapper, PathBuf}, release::Release, schema};

#[derive(Debug, Clone, HasQuery, Identifiable, Associations, QueryableByName)]
#[diesel(table_name = schema::track)]
#[diesel(primary_key(file))]
#[diesel(belongs_to(Release, foreign_key = album))]
#[diesel(belongs_to(AlbumArtist, foreign_key = album_artist))]
pub struct Track {
    file: PathBuf,
    duration: Duration,

    title: ArcStr,
    album: ArcStr,
    album_artist: ArcStr,
    artists_joined: Option<ArcStr>,
    // artists: Vec<Box<str>>,

    #[diesel(deserialize_as = OptionU16Wrapper)]
    track_num: Option<u16>,
    #[diesel(deserialize_as = OptionU16Wrapper)]
    disc_num: Option<u16>,
    mb_id: Option<ArcStr>,
}

impl Track {
    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn duration(&self) -> &Duration {
        &self.duration
    }

    pub fn title(&self) -> &ArcStr {
        &self.title
    }

    pub fn album(&self) -> &ArcStr {
        &self.album
    }

    pub fn artist(&self) -> &ArcStr {
        &self.album_artist
    }

    pub fn all_artists(&self) -> Option<&ArcStr> {
        self.artists_joined.as_ref()
    }

    // pub fn all_artists_iter(&self) -> impl Iterator<Item = &ArcStr> {
    //     self.artists.iter()
    // }
}