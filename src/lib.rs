use std::{cmp::Ordering, collections::BTreeMap, fs::File, num::NonZero, path::{Path, PathBuf}, sync::Arc, time::Duration};

use arcstr::ArcStr;
use derive_more::Deref;
use metaflac::block::VorbisComment;

pub trait FromFlacMeta: Sized {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self>;
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonthAndDay {
    month: NonZero<u8>,
    day: NonZero<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    year: u16,
    rest: Option<MonthAndDay>,
}

#[allow(clippy::ptr_arg)]
pub fn vec_as_one<T>(vec: &Vec<T>) -> Option<&T> {
    slice_as_one(vec)
}

pub fn slice_as_one<T>(slice: &[T]) -> Option<&T> {
    match slice {
        [t] => Some(t),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackMetadata {
    title: ArcStr,
    album: ArcStr,
    album_artist: ArcStr,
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

    pub fn all_artist(&self) -> impl Iterator<Item = &ArcStr> {
        self.artists.iter()
    }
}

impl FromFlacMeta for TrackMetadata {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self> {
        Some(TrackMetadata {
            title: vorbis.get("TITLE")
                .and_then(vec_as_one)?
                .into(),
            album: vorbis.get("ALBUM")
                .and_then(vec_as_one)?
                .into(),
            album_artist: vorbis.get("ALBUMARTIST")
                .and_then(vec_as_one)?
                .into(),
            artists: vorbis.get("ARTISTS")?
                .iter()
                .map(ArcStr::from)
                .collect(),
            track_num: vorbis.get("TRACKNUMBER")
                .and_then(vec_as_one)
                .and_then(|num| num.parse().ok()),
            disc_num: vorbis.get("DISCNUMBER")
                .and_then(vec_as_one)
                .and_then(|num| num.parse().ok()),
            mb_id: vorbis.get("MUSICBRAINZ_TRACKID")
                .and_then(vec_as_one)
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

    og_date: Option<ArcStr>, // or year
    date: Option<ArcStr>,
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

    pub fn og_date(&self) -> Option<&ArcStr> {
        self.og_date.as_ref().or(self.date.as_ref())
    }
}

impl FromFlacMeta for ReleaseMetadata {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self> {
        Some(ReleaseMetadata {
            title: vorbis.get("ALBUM")
                .and_then(vec_as_one)?
                .into(),
            artist: vorbis.get("ALBUMARTIST")
                .and_then(vec_as_one)?
                .into(),
            og_date: todo!(),
            date: todo!(),
            rel_type: vorbis.get("RELEASETYPE")
                .and_then(vec_as_one)
                .map(ArcStr::from),
            media: vorbis.get("MEDIA")
                .and_then(vec_as_one)
                .map(ArcStr::from),
            track_count: vorbis.get("TRACKTOTAL")
                .and_then(vec_as_one)
                .and_then(|num| num.parse().ok()),
            disc_count: vorbis.get("DISCTOTAL")
                .and_then(vec_as_one)
                .and_then(|num| num.parse().ok())
                .or_else(
                    || vorbis.get("TOTALDISCS")
                        .and_then(vec_as_one)
                        .and_then(|num| num.parse().ok())
                ),
            mb_id: vorbis.get("MUSICBRAINZ_ALBUMID")
                .and_then(vec_as_one)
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
                .and_then(vec_as_one)?
                .into(),
            sort_name: vorbis.get("ALBUMARTISTSORT")
                .and_then(vec_as_one)
                .map(ArcStr::from),
            mb_id: vorbis.get("MUSICBRAINZ_ALBUMARTISTID")
                .and_then(vec_as_one)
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

#[derive(Debug, Clone, Deref)]
pub struct Track {
    #[deref]
    meta: TrackMetadata,
    duration: Duration,
    file: PathBuf,
}

impl Track {
    pub fn meta(&self) -> &TrackMetadata {
        &self.meta
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn duration(&self) -> &Duration {
        &self.duration
    }
}

#[derive(Debug, Clone, Deref)]
pub struct Release {
    #[deref]
    meta: ReleaseMetadata,
    dir: PathBuf,
    tracklists: Vec<Tracklist>,
}

impl Release {
    pub fn meta(&self) -> &ReleaseMetadata {
        &self.meta
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn tracklists(&self) -> impl Iterator<Item = &Tracklist> {
        self.tracklists.iter()
    }

    pub fn cover(&self) -> Option<File> {
        File::open(self.dir.join("cover.jpg")).ok()
    }
}

#[derive(Debug, Clone)]
pub struct Tracklist;

#[derive(Debug, Clone, Deref)]
pub struct Artist {
    #[deref]
    meta: ArtistMetadata,
    dir: PathBuf,
}

impl Artist {
    pub fn meta(&self) -> &ArtistMetadata {
        &self.meta
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn icon(&self) -> Option<File> {
        File::open(self.dir.join("icon.png"))
            .ok()
            .or_else(|| File::open(self.dir.join("text.png")).ok())
    }

    pub fn text(&self) -> Option<File> {
        File::open(self.dir.join("text.png"))
            .ok()
            .or_else(|| File::open(self.dir.join("icon.png")).ok())
    }

    pub fn mug(&self) -> Option<File> {
        File::open(self.dir.join("mug.jpg"))
            .ok()
            .or_else(|| self.icon())
    }

    pub fn bg(&self) -> Option<File> {
        File::open(self.dir.join("bg.jpg")).ok()
    }
}

// Owns all tracks, albums and artists
#[derive(Debug, Clone)]
pub struct Library {
    track: BTreeMap<ArcStr, Arc<Track>>,
    album: BTreeMap<ArcStr, Arc<Release>>,
    artist: BTreeMap<ArcStr, Arc<Artist>>,
}

impl Library {
    pub fn open_directory(dir: &Path) -> Library {
        // Walk the directory, assuming the Artist/Album/ structure
        todo!()
    }
}

pub struct History;

pub struct Queue;

pub struct Playlist;
pub struct Set;

pub trait Enqueque {}
pub trait Shuffle: Enqueque {}
pub trait Play {}
pub trait Collection: Enqueque + Shuffle {}