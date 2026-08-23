use std::cmp::Ordering;

use arcstr::ArcStr;
use metaflac::block::VorbisComment;

use crate::metadata::{Date, util};

pub trait FromFlacMeta: Sized {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackMetadata {
    title: ArcStr,
    album: ArcStr,
    album_artist: ArcStr,
    artists_joined: ArcStr,
    artists: Vec<ArcStr>,

    track_num: Option<u16>,
    disc_num: Option<u16>,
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

    pub fn all_artists_iter(&self) -> impl Iterator<Item = &ArcStr> {
        self.artists.iter()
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
            artists: vorbis.get("ARTISTS")?
                .iter()
                .map(ArcStr::from)
                .collect(),
            track_num: vorbis.get("TRACKNUMBER")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok()),
            disc_num: vorbis.get("DISCNUMBER")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok()),
            mb_id: vorbis.get("MUSICBRAINZ_TRACKID")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
        })
    }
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
            .then(self.artists.cmp(&other.artists))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseMetadata {
    title: ArcStr,
    artist: ArcStr,

    og_date: Option<Date>,
    date: Option<Date>,
    rel_type: Option<ArcStr>,
    media: Option<ArcStr>,

    track_count: Option<u16>,
    disc_count: Option<u16>,
    mb_id: Option<ArcStr>,
}

impl ReleaseMetadata {
    pub fn title(&self) -> &ArcStr {
        &self.title
    }

    pub fn artist(&self) -> &ArcStr {
        &self.artist
    }

    pub fn og_date(&self) -> Option<&Date> {
        self.og_date.as_ref().or(self.date.as_ref())
    }
}

impl FromFlacMeta for ReleaseMetadata {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self> {
        let og_date = vorbis.get("ORIGINALDATE")
            .and_then(util::vec_as_one)
            .map(String::as_str);

        let date = vorbis.get("DATE")
            .and_then(util::vec_as_one)
            .map(String::as_str);

        Some(ReleaseMetadata {
            title: vorbis.get("ALBUM")
                .and_then(util::vec_as_one)?
                .into(),
            artist: vorbis.get("ALBUMARTIST")
                .and_then(util::vec_as_one)?
                .into(),
            og_date: og_date.and_then(Date::from_date)
                .or_else(|| og_date.and_then(Date::from_year)),
            date: date.and_then(Date::from_date)
                .or_else(|| date.and_then(Date::from_year)),
            rel_type: vorbis.get("RELEASETYPE")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
            media: vorbis.get("MEDIA")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
            track_count: vorbis.get("TRACKTOTAL")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok()),
            disc_count: vorbis.get("DISCTOTAL")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok())
                .or_else(
                    || vorbis.get("TOTALDISCS")
                        .and_then(util::vec_as_one)
                        .and_then(|num| num.parse().ok())
                ),
            mb_id: vorbis.get("MUSICBRAINZ_ALBUMID")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
        })
    }
}

impl PartialOrd for ReleaseMetadata {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ReleaseMetadata {
    fn cmp(&self, other: &Self) -> Ordering {
        self.artist.cmp(&other.artist)
            .then(self.og_date.cmp(&other.og_date))
            .then(self.date.cmp(&other.date))
            .then(self.title.cmp(&other.title))
            .then(self.rel_type.cmp(&other.rel_type))
            .then(self.media.cmp(&other.media))
            .then(self.disc_count.cmp(&other.disc_count))
            .then(self.track_count.cmp(&other.track_count))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistMetadata {
    name: ArcStr,
    sort_name: Option<ArcStr>,
    mb_id: Option<ArcStr>,
}

impl ArtistMetadata {
    pub fn name(&self) -> &ArcStr {
        &self.name
    }

    pub fn sort_name(&self) -> &ArcStr {
        self.sort_name.as_ref().unwrap_or(&self.name)
    }
}

impl FromFlacMeta for ArtistMetadata {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self> {
        Some(ArtistMetadata {
            name: vorbis.get("ALBUMARTIST")
                .and_then(util::vec_as_one)?
                .into(),
            sort_name: vorbis.get("ALBUMARTISTSORT")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
            mb_id: vorbis.get("MUSICBRAINZ_ALBUMARTISTID")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
        })
    }
}

impl PartialOrd for ArtistMetadata {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ArtistMetadata {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name.cmp(&other.name)
            .then(self.sort_name.cmp(&other.sort_name))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}