//! Orders that the user can choose for artists and albums, beyond library order.

/// Something to sort rows by.
pub trait SortKey: Copy + Eq + 'static {
    /// Every key, in the order offered.
    const ALL: &'static [Self];

    /// An SQL expression over the row being sorted. Null when the row has no value, such as an
    /// artist that has never been played.
    fn sql(self) -> &'static str;

    /// Whether it sorts in descending order unless reversed, as counts and recent plays do.
    fn descending(self) -> bool;

    /// A name that doesn't change, for saving.
    fn name(self) -> &'static str;

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|key| key.name() == name)
    }
}

/// A way of ordering album artists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistKey {
    Name,
    FirstRelease,
    AlbumCount,
    TrackCount,
    RecentlyPlayed,
}

impl SortKey for ArtistKey {
    const ALL: &'static [Self] = &[
        ArtistKey::Name,
        ArtistKey::FirstRelease,
        ArtistKey::AlbumCount,
        ArtistKey::TrackCount,
        ArtistKey::RecentlyPlayed,
    ];

    fn sql(self) -> &'static str {
        match self {
            ArtistKey::Name => "artist.sort_name",
            ArtistKey::FirstRelease => {
                "(SELECT min(coalesce(album.original_date, album.date)) FROM album \
                    WHERE album.artist_dir = artist.artist_dir)"
            },
            ArtistKey::AlbumCount => {
                "(SELECT count(*) FROM album WHERE album.artist_dir = artist.artist_dir)"
            },
            ArtistKey::TrackCount => {
                "(SELECT sum(album.track_count) FROM album WHERE album.artist_dir = artist.artist_dir)"
            },
            ArtistKey::RecentlyPlayed => {
                "(SELECT max(played.history_id) FROM history.history AS played \
                    JOIN track USING (track_path) WHERE track.artist_dir = artist.artist_dir)"
            },
        }
    }

    fn descending(self) -> bool {
        matches!(self, ArtistKey::AlbumCount | ArtistKey::TrackCount | ArtistKey::RecentlyPlayed)
    }

    fn name(self) -> &'static str {
        match self {
            ArtistKey::Name => "name",
            ArtistKey::FirstRelease => "first_release",
            ArtistKey::AlbumCount => "album_count",
            ArtistKey::TrackCount => "track_count",
            ArtistKey::RecentlyPlayed => "recently_played",
        }
    }
}

/// A way of ordering albums.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumKey {
    ArtistName,
    Title,
    Release,
    TrackCount,
    RecentlyPlayed,
}

impl SortKey for AlbumKey {
    const ALL: &'static [Self] = &[
        AlbumKey::ArtistName,
        AlbumKey::Title,
        AlbumKey::Release,
        AlbumKey::TrackCount,
        AlbumKey::RecentlyPlayed,
    ];

    fn sql(self) -> &'static str {
        match self {
            AlbumKey::ArtistName => "artist.sort_name",
            AlbumKey::Title => "album.title COLLATE NOCASE",
            AlbumKey::Release => "coalesce(album.original_date, album.date)",
            AlbumKey::TrackCount => "album.track_count",
            AlbumKey::RecentlyPlayed => {
                "(SELECT max(played.history_id) FROM history.history AS played \
                    JOIN track USING (track_path) WHERE track.album_dir = album.album_dir)"
            },
        }
    }

    fn descending(self) -> bool {
        matches!(self, AlbumKey::TrackCount | AlbumKey::RecentlyPlayed)
    }

    fn name(self) -> &'static str {
        match self {
            AlbumKey::ArtistName => "artist_name",
            AlbumKey::Title => "title",
            AlbumKey::Release => "release",
            AlbumKey::TrackCount => "track_count",
            AlbumKey::RecentlyPlayed => "recently_played",
        }
    }
}

/// A key, and which way to sort by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortBy<K> {
    pub key: K,
    pub descending: bool,
}

impl<K: SortKey> SortBy<K> {
    /// Sorts by a key in its usual direction.
    pub fn new(key: K) -> Self {
        SortBy { key, descending: key.descending() }
    }

    /// A name that doesn't change, for saving, such as `name ascending`.
    pub fn to_name(self) -> String {
        format!("{} {}", self.key.name(), if self.descending { "descending" } else { "ascending" })
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let (key, direction) = name.split_once(' ')?;
        let descending = match direction {
            "ascending" => false,
            "descending" => true,
            _ => return None,
        };
        Some(SortBy { key: K::from_name(key)?, descending })
    }
}

/// A sort, with another to break ties. Rows that still tie are in library order. Missing values,
/// such as of an artist that has never been played, come last either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sorting<K> {
    pub primary: SortBy<K>,
    pub secondary: SortBy<K>,
}

impl<K: SortKey> Sorting<K> {
    /// The terms of an `ORDER BY` clause, made only from the keys' own expressions.
    pub(crate) fn order_by(self) -> String {
        [self.primary, self.secondary]
            .map(|SortBy { key, descending }| {
                let direction = if descending { "DESC" } else { "ASC" };
                format!("({sql}) IS NULL, {sql} {direction}", sql = key.sql())
            })
            .join(", ")
    }
}

impl Default for Sorting<ArtistKey> {
    fn default() -> Self {
        Sorting {
            primary: SortBy::new(ArtistKey::Name),
            secondary: SortBy::new(ArtistKey::FirstRelease),
        }
    }
}

impl Default for Sorting<AlbumKey> {
    fn default() -> Self {
        Sorting {
            primary: SortBy::new(AlbumKey::ArtistName),
            secondary: SortBy::new(AlbumKey::Release),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AlbumKey, ArtistKey, SortBy, SortKey};

    #[test]
    fn names_round_trip() {
        for &key in ArtistKey::ALL {
            for descending in [false, true] {
                let sort = SortBy { key, descending };
                assert_eq!(SortBy::from_name(&sort.to_name()), Some(sort));
            }
        }
        for &key in AlbumKey::ALL {
            assert_eq!(AlbumKey::from_name(key.name()), Some(key));
        }
        assert_eq!(SortBy::<ArtistKey>::from_name("name sideways"), None);
        assert_eq!(SortBy::<ArtistKey>::from_name("unknown ascending"), None);
    }
}
