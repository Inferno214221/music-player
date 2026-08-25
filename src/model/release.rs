use std::{cmp::Ordering, fs::File, path::Path};

use derive_more::Deref;
use diesel::{HasQuery, associations::{Associations, HasTable, Identifiable}, deserialize::QueryableByName};
use metaflac::block::VorbisComment;

use crate::{model::{artist::AlbumArtist, date::Date, new_types::{ArcStr, OptionU16, PathBuf}, parse_metadata::FromFlacMeta, schema::{self, release}}, util};

#[derive(Debug, Clone, Deref, PartialEq, Eq, HasQuery, QueryableByName)]
#[diesel(table_name = schema::release)]
pub struct Release {
    dir: PathBuf,

    #[deref]
    #[diesel(embed)]
    pub meta: ReleaseMetadata,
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

    pub fn meta(&self) -> &ReleaseMetadata {
        &self.meta
    }
}

impl PartialOrd for Release {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Release {
    fn cmp(&self, other: &Self) -> Ordering {
        self.meta.cmp(&other.meta)
            .then(self.dir.cmp(&other.dir))
    }
}

impl HasTable for Release {
    type Table = release::table;

    fn table() -> Self::Table {
        release::table
    }
}

impl<'ident> Identifiable for &'ident Release {
    type Id = <&'ident ReleaseMetadata as Identifiable>::Id;

    fn id(self) -> Self::Id {
        self.meta.id()
    }
}

impl<'ident> Identifiable for &'_ &'ident Release {
    type Id = <&'ident ReleaseMetadata as Identifiable>::Id;

    fn id(self) -> Self::Id {
        self.meta.id()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Identifiable, Associations, QueryableByName)]
#[diesel(table_name = schema::release)]
#[diesel(primary_key(title, artist))]
#[diesel(belongs_to(AlbumArtist, foreign_key = artist))]
pub struct ReleaseMetadata {
    title: ArcStr,
    artist: ArcStr,

    og_date: Option<Date>,
    date: Option<Date>,
    rel_type: Option<ArcStr>,
    media: Option<ArcStr>,

    track_count: OptionU16,
    disc_count: OptionU16,
    mb_id: Option<ArcStr>,

    // tracklists: Vec<Tracklist>,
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
            track_count: OptionU16::from(vorbis.get("TRACKTOTAL")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok())),
            disc_count: OptionU16::from(vorbis.get("DISCTOTAL")
                .and_then(util::vec_as_one)
                .and_then(|num| num.parse().ok())
                .or_else(
                    || vorbis.get("TOTALDISCS")
                        .and_then(util::vec_as_one)
                        .and_then(|num| num.parse().ok())
                )),
            mb_id: vorbis.get("MUSICBRAINZ_ALBUMID")
                .and_then(util::vec_as_one)
                .map(ArcStr::from),
        })
    }
}