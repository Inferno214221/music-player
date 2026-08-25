use std::{cmp::Ordering, fs::File, path::Path};

use derive_more::Deref;
use diesel::{HasQuery, associations::Identifiable};
use metaflac::block::VorbisComment;

use crate::{model::{new_types::{ArcStr, PathBuf}, parse_metadata::FromFlacMeta, schema}, util};

#[derive(Debug, Clone, Deref, PartialEq, Eq, HasQuery)]
#[diesel(table_name = schema::album_artist)]
pub struct AlbumArtist {
    dir: PathBuf,

    #[deref]
    #[diesel(embed)]
    meta: AlbumArtistMetadata,
}

impl AlbumArtist {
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

    pub fn meta(&self) -> &AlbumArtistMetadata {
        &self.meta
    }
}

impl PartialOrd for AlbumArtist {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AlbumArtist {
    fn cmp(&self, other: &Self) -> Ordering {
        self.meta.cmp(&other.meta)
            .then(self.dir.cmp(&other.dir))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Identifiable)]
#[diesel(table_name = schema::album_artist)]
#[diesel(primary_key(name))]
pub struct AlbumArtistMetadata {
    name: ArcStr,
    sort_name: Option<ArcStr>,
    mb_id: Option<ArcStr>,
}

impl AlbumArtistMetadata {
    pub fn id(&self) -> &ArcStr {
        &self.name
    }

    pub fn name(&self) -> &ArcStr {
        &self.name
    }

    pub fn sort_name(&self) -> &ArcStr {
        self.sort_name.as_ref().unwrap_or(&self.name)
    }
}

impl PartialOrd for AlbumArtistMetadata {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AlbumArtistMetadata {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name.cmp(&other.name)
            .then(self.sort_name.cmp(&other.sort_name))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}

impl FromFlacMeta for AlbumArtistMetadata {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self> {
        Some(AlbumArtistMetadata {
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

#[derive(Debug, Clone, Deref, PartialEq, Eq, PartialOrd, Ord, HasQuery)]
#[diesel(table_name = schema::artist)]
pub struct Artist {
    #[deref]
    #[diesel(embed)]
    meta: ArtistMetadata,
}

impl Artist {
    pub fn meta(&self) -> &ArtistMetadata {
        &self.meta
    }
}

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Identifiable)]
#[diesel(table_name = schema::artist)]
#[diesel(primary_key(name))]
pub struct ArtistMetadata {
    name: ArcStr,
    sort_name: Option<ArcStr>,
    mb_id: Option<ArcStr>,
}


impl ArtistMetadata {
    pub fn id(&self) -> &ArcStr {
        &self.name
    }

    pub fn name(&self) -> &ArcStr {
        &self.name
    }

    pub fn sort_name(&self) -> &ArcStr {
        self.sort_name.as_ref().unwrap_or(&self.name)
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