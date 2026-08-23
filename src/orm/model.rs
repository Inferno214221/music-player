use std::path::PathBuf;

use diesel::{HasQuery, associations::{Associations, Identifiable}};

use crate::orm::schema;

#[derive(Debug, Clone, HasQuery, Identifiable, Associations)]
#[diesel(table_name = schema::track)]
#[diesel(primary_key(file))]
#[diesel(belongs_to(Release, foreign_key = album))]
pub struct Track {
    #[diesel(deserialize_as = String)]
    file: PathBuf,
    duration: i32,

    title: String,
    album: String,
    album_artist: String,
    artists_joined: Option<String>,
    // artists: Vec<Box<str>>,

    track_num: Option<i32>,
    disc_num: Option<i32>,
    mb_id: Option<String>,
}

#[derive(Debug, Clone, HasQuery, Identifiable)]
#[diesel(table_name = schema::release)]
#[diesel(primary_key(title, artist))]
pub struct Release {
    title: String,
    artist: String,
    #[diesel(deserialize_as = String)]
    dir: PathBuf,

    og_date: Option<String>,
    date: Option<String>,
    rel_type: Option<String>,
    media: Option<String>,

    track_count: Option<i32>,
    disc_count: Option<i32>,
    mb_id: Option<String>,

    // tracklists: Vec<Tracklist>,
}