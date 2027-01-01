//! Paths that identify rows. All are relative to the library's root, and UTF-8.

use std::{path::Path, sync::Arc};

use derive_more::Display;
use diesel::{backend::Backend, deserialize::{self, FromSql, FromSqlRow}, expression::AsExpression, serialize::{self, Output, ToSql}, sql_types::Text, sqlite::Sqlite};

macro_rules! identifying_paths {
    ($($(#[$meta:meta])* $name:ident;)*) => {$(
        $(#[$meta])*
        #[derive(Debug, Display, Clone, Hash, PartialEq, Eq, PartialOrd, Ord, FromSqlRow, AsExpression)]
        #[diesel(sql_type = Text)]
        pub struct $name(Arc<str>);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn as_path(&self) -> &Path {
                Path::new(self.as_str())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                $name(value.into())
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                $name(value.into())
            }
        }

        impl FromSql<Text, Sqlite> for $name {
            fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
                Arc::<str>::from_sql(bytes).map($name)
            }
        }

        impl ToSql<Text, Sqlite> for $name {
            fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
                <Arc<str> as ToSql<Text, Sqlite>>::to_sql(&self.0, out)
            }
        }
    )*};
}

identifying_paths! {
    /// `Artist`
    ArtistDir;
    /// `Artist/Album`
    AlbumDir;
    /// `Artist/Album/file`
    TrackPath;
    /// `Artist/Album/file.m3u`
    TracklistPath;
}

impl ArtistDir {
    pub fn album(&self, name: &str) -> AlbumDir {
        format!("{self}/{name}").into()
    }
}

impl AlbumDir {
    pub fn track(&self, file_name: &str) -> TrackPath {
        format!("{self}/{file_name}").into()
    }

    pub fn tracklist(&self, file_name: &str) -> TracklistPath {
        format!("{self}/{file_name}").into()
    }
}

/// Splits `Artist/Album/file` into its album's directory and its file's name.
fn split_file(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

impl TrackPath {
    pub fn album(&self) -> AlbumDir {
        split_file(self.as_str()).0.into()
    }

    pub fn file_name(&self) -> &str {
        split_file(self.as_str()).1
    }

    /// `Album/file`, without the artist's directory.
    pub fn within_artist(&self) -> &str {
        self.as_str().split_once('/').map_or(self.as_str(), |(_, rest)| rest)
    }
}

impl TracklistPath {
    pub fn album(&self) -> AlbumDir {
        split_file(self.as_str()).0.into()
    }

    pub fn file_name(&self) -> &str {
        split_file(self.as_str()).1
    }
}
