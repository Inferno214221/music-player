use std::{cmp::Ordering, path::Path};

use derive_more::Deref;
use diesel::{HasQuery, associations::{Associations, Identifiable}, deserialize::QueryableByName, prelude::Insertable};
use metaflac::block::VorbisComment;

use crate::{model::{artist::AlbumArtist, new_types::{ArcStr, Duration, OptionU16, PathBuf}, parse_metadata::FromFlacMeta, release::Release, schema}, util};

#[derive(Debug, Clone, PartialEq, Eq, Deref, HasQuery, Insertable, Identifiable, QueryableByName)]
#[diesel(table_name = schema::track)]
#[diesel(primary_key(file))]
pub struct Track {
    // TODO: remove pub
    pub file: PathBuf,
    pub duration: Duration,

    #[deref]
    #[diesel(embed)]
    pub meta: TrackMetadata,
}

impl Track {
    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn duration(&self) -> &Duration {
        &self.duration
    }

    pub fn meta(&self) -> &TrackMetadata {
        &self.meta
    }
}

impl PartialOrd for Track {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Track {
    fn cmp(&self, other: &Self) -> Ordering {
        self.meta.cmp(&other.meta)
            .then(self.file.cmp(&other.file))
            .then(self.duration.cmp(&other.duration))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable, Associations, QueryableByName)]
#[diesel(table_name = schema::track)]
#[diesel(belongs_to(Release, foreign_key = album))]
#[diesel(belongs_to(AlbumArtist, foreign_key = album_artist))]
pub struct TrackMetadata {
    title: ArcStr,
    album: ArcStr,
    album_artist: ArcStr,
    artists_joined: ArcStr,
    // artists: Vec<Box<str>>,

    track_num: OptionU16,
    disc_num: OptionU16,
    mb_id: Option<ArcStr>,
}

impl TrackMetadata {
    pub fn title(&self) -> &ArcStr {
        &self.title
    }

    pub fn album(&self) -> &ArcStr {
        &self.album
    }

    pub fn artist(&self) -> &ArcStr {
        &self.album_artist
    }

    pub fn all_artists(&self) -> &ArcStr {
        &self.artists_joined
    }

    // pub fn all_artists_iter(&self) -> impl Iterator<Item = &ArcStr> {
    //     self.artists.iter()
    // }
}

impl PartialOrd for TrackMetadata {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TrackMetadata {
    fn cmp(&self, other: &Self) -> Ordering {
        self.album_artist.cmp(&other.album_artist)
            .then(self.album.cmp(&other.album))
            .then(self.disc_num.cmp(&other.disc_num))
            .then(self.track_num.cmp(&other.track_num))
            .then(self.title.cmp(&other.title))
            .then(self.artists_joined.cmp(&other.artists_joined))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}

impl FromFlacMeta for TrackMetadata {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self> {
        Some(TrackMetadata {
            title: vorbis.get("TITLE")
                .and_then(util::vec_as_one)?
                .into(),
            album: vorbis.get("ALBUM")
                .and_then(util::vec_as_one)?
                .into(),
            album_artist: vorbis.get("ALBUMARTIST")
                .and_then(util::vec_as_one)?
                .into(),
            artists_joined: vorbis.get("ARTIST")
                .and_then(util::vec_as_one)?
                .into(),
            // artists: vorbis.get("ARTISTS")?
            //     .iter()
            //     .map(ArcStr::from)
            //     .collect(),
            track_num: OptionU16::from(vorbis.get("TRACKNUMBER")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok())),
            disc_num: OptionU16::from(vorbis.get("DISCNUMBER")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok())),
            mb_id: vorbis.get("MUSICBRAINZ_TRACKID")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
        })
    }
}