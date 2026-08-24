use std::{cmp::Ordering, fs::File, path::Path};

use diesel::{HasQuery, associations::Identifiable};

use crate::model::{new_types::{ArcStr, PathBuf}, schema};

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Identifiable)]
#[diesel(table_name = schema::album_artist)]
#[diesel(primary_key(name))]
pub struct AlbumArtist {
    name: ArcStr,
    sort_name: Option<ArcStr>,
    dir: PathBuf,
    mb_id: Option<ArcStr>,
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
}

impl PartialOrd for AlbumArtist {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AlbumArtist {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name.cmp(&other.name)
            .then(self.sort_name.cmp(&other.sort_name))
            .then(self.dir.cmp(&other.dir))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Identifiable)]
#[diesel(table_name = schema::artist)]
#[diesel(primary_key(name))]
pub struct Artist {
    name: ArcStr,
    sort_name: Option<ArcStr>,
    mb_id: Option<ArcStr>,
}

impl PartialOrd for Artist {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Artist {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name.cmp(&other.name)
            .then(self.sort_name.cmp(&other.sort_name))
            .then(self.mb_id.cmp(&other.mb_id))
    }
}