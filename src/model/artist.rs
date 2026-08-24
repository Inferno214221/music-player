use std::{fs::File, path::Path};

use crate::model::new_types::{ArcStr, PathBuf};

#[derive(Debug, Clone)]
pub struct AlbumArtist {
    name: ArcStr,
    sort_name: ArcStr,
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

#[derive(Debug, Clone)]
pub struct Artist {
    name: ArcStr,
    sort_name: ArcStr,
    mb_id: Option<ArcStr>,
}