use diesel::prelude::*;

use super::{ArcStr, ArtistDir, PathBuf};
use crate::library::schema;

/// An album artist.
#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable)]
#[diesel(table_name = schema::artist)]
pub struct Artist {
    pub(crate) artist_dir: ArtistDir,
    pub(crate) name: ArcStr,
    pub(crate) sort_name: ArcStr,
    pub(crate) mug: Option<PathBuf>,
    pub(crate) background: Option<PathBuf>,
    pub(crate) stylised_name: Option<PathBuf>,
    pub(crate) icon: Option<PathBuf>,
}

impl Artist {
    pub fn dir(&self) -> &ArtistDir {
        &self.artist_dir
    }

    pub fn name(&self) -> &ArcStr {
        &self.name
    }

    pub fn sort_name(&self) -> &ArcStr {
        &self.sort_name
    }

    pub fn mug(&self) -> Option<&PathBuf> {
        self.mug.as_ref().or_else(|| self.icon())
    }

    pub fn background(&self) -> Option<&PathBuf> {
        self.background.as_ref()
    }

    pub fn stylised_name(&self) -> Option<&PathBuf> {
        self.stylised_name.as_ref().or(self.icon.as_ref())
    }

    pub fn icon(&self) -> Option<&PathBuf> {
        self.icon.as_ref().or(self.stylised_name.as_ref())
    }
}
