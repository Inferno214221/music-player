use std::sync::Arc;

use diesel::prelude::*;

use super::{ArcPath, ArtistDir};
use crate::library::schema;

/// An album artist.
#[derive(Debug, Clone, PartialEq, Eq, HasQuery, Insertable)]
#[diesel(table_name = schema::artist)]
pub struct Artist {
    pub(crate) artist_dir: ArtistDir,
    pub(crate) name: Arc<str>,
    pub(crate) sort_name: Arc<str>,
    pub(crate) mug: Option<ArcPath>,
    pub(crate) background: Option<ArcPath>,
    pub(crate) stylised_name: Option<ArcPath>,
    pub(crate) icon: Option<ArcPath>,
}

impl Artist {
    pub fn dir(&self) -> &ArtistDir {
        &self.artist_dir
    }

    pub fn name(&self) -> &Arc<str> {
        &self.name
    }

    pub fn sort_name(&self) -> &Arc<str> {
        &self.sort_name
    }

    pub fn mug(&self) -> Option<&ArcPath> {
        self.mug.as_ref()
    }

    pub fn background(&self) -> Option<&ArcPath> {
        self.background.as_ref()
    }

    pub fn stylised_name(&self) -> Option<&ArcPath> {
        self.stylised_name.as_ref().or(self.icon.as_ref())
    }

    pub fn icon(&self) -> Option<&ArcPath> {
        self.icon.as_ref().or(self.stylised_name.as_ref())
    }
}
