use dioxus::prelude::*;

use super::{
    components::notices::NoticeList,
    library::LibrarySettings,
    navigation::{Navigator, Tab, View},
    pages::{
        artist_album::{AlbumPage, ArtistPage, ArtistSongsPage},
        grids::{AlbumGrid, ArtistGrid},
        history::HistoryTab,
        lyrics::LyricsPage,
        sorting::{AlbumSortControls, ArtistAlbumSortControls, ArtistSortControls},
    },
    playlist_page::PlaylistPage,
    playlists::{PlaylistFilterControls, PlaylistGrid},
    queries::QueryPage,
};

/// The right side of the window: the tabs, and the page that is open.
#[component]
pub(super) fn Content() -> Element {
    let navigator = use_context::<Navigator>();
    let settings = use_context::<LibrarySettings>();
    let notices = use_context::<NoticeList>();
    let tab = navigator.tab();
    let view = navigator.current();
    // On phones, the panes are scrolled between, starting at the sidebar.
    #[cfg(desktop)]
    let onmounted = |_: MountedEvent| {};
    #[cfg(not(desktop))]
    let onmounted = {
        let panes = use_context::<super::panes::Panes>();
        move |event| panes.content_mounted(event)
    };

    rsx! {
        main { class: "content", onmounted,
            nav { class: "tabs",
                for each in Tab::ALL {
                    button {
                        key: "{each.label()}",
                        class: if each == tab { "tab open" } else { "tab" },
                        onclick: {
                            let settings = settings.clone();
                            move |_| {
                                navigator.open_tab(each);
                                each.save(&settings, notices);
                            }
                        },
                        {each.label()}
                    }
                }
                // Only while a grid is open, at the right.
                match view {
                    View::Tab(Tab::Artists) => rsx! { ArtistSortControls {} },
                    View::Tab(Tab::Albums) => rsx! { AlbumSortControls {} },
                    View::Tab(Tab::Playlists) => rsx! { PlaylistFilterControls {} },
                    View::Artist(_) | View::ArtistSongs(_) => rsx! { ArtistAlbumSortControls {} },
                    _ => rsx! {},
                }
            }
            // Each page is keyed, so that opening another starts at its top.
            match navigator.current() {
                View::Tab(Tab::Artists) => rsx! { ArtistGrid {} },
                View::Tab(Tab::Albums) => rsx! { AlbumGrid {} },
                View::Tab(Tab::Playlists) => rsx! { PlaylistGrid {} },
                View::Tab(Tab::History) => rsx! { HistoryTab {} },
                View::Artist(dir) => rsx! { ArtistPage { key: "{dir}", dir } },
                View::ArtistSongs(dir) => rsx! { ArtistSongsPage { key: "{dir}", dir } },
                View::Album(dir) => rsx! { AlbumPage { key: "{dir}", dir } },
                View::Playlist(file) => rsx! {
                    PlaylistPage { key: "{file}", file }
                },
                View::Query(file) => rsx! {
                    QueryPage { key: "{file}", file }
                },
                // Not keyed by its song, so that it stays as it is when synchronising is turned on
                // or off. It starts each song's lyrics at the top itself.
                View::Lyrics(song) => rsx! { LyricsPage { key: "{navigator.depth()}", song } },
            }
        }
    }
}
