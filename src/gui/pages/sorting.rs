//! How the Artists and Albums grids are sorted, which is chosen beside the tabs and saved.

use dioxus::prelude::*;

use crate::gui::{
    components::{icons::{Icon, ThemeIcon}, notices::NoticeList, search::SearchControls},
    library::LibrarySettings,
};
use crate::{
    app_data::Settings,
    library::{AlbumKey, ArtistKey, SortBy, SortKey, Sorting},
};

/// A key's name in the interface.
pub(crate) trait Label: SortKey {
    fn label(self) -> &'static str;
}

impl Label for ArtistKey {
    fn label(self) -> &'static str {
        match self {
            ArtistKey::Name => "Name",
            ArtistKey::FirstRelease => "First Album Release",
            ArtistKey::AlbumCount => "Number of Albums",
            ArtistKey::TrackCount => "Number of Tracks",
            ArtistKey::RecentlyPlayed => "Recently Played",
        }
    }
}

impl Label for AlbumKey {
    fn label(self) -> &'static str {
        match self {
            AlbumKey::ArtistName => "Artist Name",
            AlbumKey::Title => "Album Name",
            AlbumKey::Release => "Release Date",
            AlbumKey::TrackCount => "Number of Tracks",
            AlbumKey::RecentlyPlayed => "Recently Played",
        }
    }
}

/// One of a grid's two sorts.
#[derive(Clone, Copy)]
enum Part {
    Primary,
    Secondary,
}

impl Part {
    /// The setting that it is saved as, for a grid.
    fn setting(self, grid: &str) -> String {
        let part = match self {
            Part::Primary => "primary",
            Part::Secondary => "secondary",
        };
        format!("{grid}.{part}")
    }
}

/// The sorts chosen for each grid, which belong to the library.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SavedSorts {
    pub(crate) artists: Sorting<ArtistKey>,
    pub(crate) albums: Sorting<AlbumKey>,
    /// Used for every artist's page.
    pub(crate) artist_albums: Sorting<AlbumKey>,
}

impl SavedSorts {
    const ARTISTS: &str = "artists";
    const ALBUMS: &str = "albums";
    const ARTIST_ALBUMS: &str = "artist_albums";

    /// Every key that sorts an artist's albums, which all have the same artist.
    const ARTIST_ALBUM_KEYS: &[AlbumKey] =
        &[AlbumKey::Title, AlbumKey::Release, AlbumKey::TrackCount, AlbumKey::RecentlyPlayed];

    /// Reads the sorts that were saved, using the default for any that weren't or can't be read.
    pub(crate) fn load(settings: &mut Settings) -> Self {
        let artist_albums = Sorting {
            primary: SortBy::new(AlbumKey::Release),
            secondary: SortBy::new(AlbumKey::Title),
        };
        SavedSorts {
            artists: Self::load_one(settings, Self::ARTISTS, Sorting::default()),
            albums: Self::load_one(settings, Self::ALBUMS, Sorting::default()),
            artist_albums: Self::load_one(settings, Self::ARTIST_ALBUMS, artist_albums),
        }
    }

    fn load_one<K: SortKey>(settings: &mut Settings, grid: &str, default: Sorting<K>) -> Sorting<K> {
        let mut read = |part: Part| {
            settings.get(&part.setting(grid)).ok().flatten().and_then(|name| SortBy::from_name(&name))
        };
        Sorting {
            primary: read(Part::Primary).unwrap_or(default.primary),
            secondary: read(Part::Secondary).unwrap_or(default.secondary),
        }
    }
}

/// The sorts in use, which the grids follow. Cheap to copy.
#[derive(Clone, Copy)]
pub(crate) struct Sorts {
    pub(crate) artists: Signal<Sorting<ArtistKey>>,
    pub(crate) albums: Signal<Sorting<AlbumKey>>,
    pub(crate) artist_albums: Signal<Sorting<AlbumKey>>,
}

impl Sorts {
    pub(crate) fn new(saved: SavedSorts) -> Self {
        Sorts {
            artists: Signal::new(saved.artists),
            albums: Signal::new(saved.albums),
            artist_albums: Signal::new(saved.artist_albums),
        }
    }
}

/// Chooses how the Artists grid is sorted.
#[component]
pub(crate) fn ArtistSortControls() -> Element {
    let sorts = use_context::<Sorts>();
    rsx! {
        SortControls::<ArtistKey> {
            sorting: sorts.artists,
            grid: SavedSorts::ARTISTS,
            keys: ArtistKey::ALL,
            searched: true,
        }
    }
}

/// Chooses how the Albums grid is sorted.
#[component]
pub(crate) fn AlbumSortControls() -> Element {
    let sorts = use_context::<Sorts>();
    rsx! {
        SortControls::<AlbumKey> {
            sorting: sorts.albums,
            grid: SavedSorts::ALBUMS,
            keys: AlbumKey::ALL,
            searched: true,
        }
    }
}

/// Chooses how the albums on every artist's page are sorted.
#[component]
pub(crate) fn ArtistAlbumSortControls() -> Element {
    let sorts = use_context::<Sorts>();
    rsx! {
        SortControls::<AlbumKey> {
            sorting: sorts.artist_albums,
            grid: SavedSorts::ARTIST_ALBUMS,
            keys: SavedSorts::ARTIST_ALBUM_KEYS,
        }
    }
}

/// A primary and a secondary sort, from `keys`, each saved as it changes, after a search field if
/// the grid is `searched`.
#[component]
fn SortControls<K: Label + std::fmt::Debug>(
    sorting: Signal<Sorting<K>>,
    grid: &'static str,
    keys: &'static [K],
    #[props(default)] searched: bool,
) -> Element {
    let settings = use_context::<LibrarySettings>();
    let mut notices = use_context::<NoticeList>();
    let current = sorting();

    // Changes one of the sorts, and saves it.
    let mut choose = move |part: Part, sort: SortBy<K>| {
        match part {
            Part::Primary => sorting.write().primary = sort,
            Part::Secondary => sorting.write().secondary = sort,
        }
        let settings = settings.clone();
        spawn(async move {
            if let Err(error) = settings.save(part.setting(grid), sort.to_name()).await {
                notices.error(format!("can't save how the grid is sorted: {error}"));
            }
        });
    };

    let mut choose_secondary = choose.clone();

    rsx! {
        div { class: "sort",
            if searched {
                SearchControls {}
            }
            span { class: "detail label", "Sort by" }
            SortChoice { sort: current.primary, keys, onchange: move |sort| choose(Part::Primary, sort) }
            span { class: "detail label", "then" }
            SortChoice {
                sort: current.secondary,
                keys,
                onchange: move |sort| choose_secondary(Part::Secondary, sort),
            }
        }
    }
}

/// A key from `keys`, and a button to reverse its direction. Choosing a key starts in its usual
/// direction.
#[component]
fn SortChoice<K: Label + std::fmt::Debug>(
    sort: SortBy<K>,
    keys: &'static [K],
    onchange: EventHandler<SortBy<K>>,
) -> Element {
    rsx! {
        select {
            onchange: move |event| {
                if let Some(key) = K::from_name(&event.value()) {
                    onchange.call(SortBy::new(key));
                }
            },
            for &key in keys {
                option { key: "{key.name()}", value: key.name(), selected: key == sort.key, {key.label()} }
            }
        }
        button {
            class: "direction",
            title: if sort.descending { "Descending" } else { "Ascending" },
            onclick: move |_| onchange.call(SortBy { descending: !sort.descending, ..sort }),
            ThemeIcon { icon: if sort.descending { Icon::SortDescending } else { Icon::SortAscending } }
        }
    }
}
