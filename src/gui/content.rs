use dioxus::prelude::*;

use super::{
    grids::{AlbumGrid, ArtistGrid},
    history_tab::HistoryTab,
    navigation::{Navigator, Tab, View},
    pages::{AlbumPage, ArtistPage},
    sorting::{AlbumSortControls, ArtistAlbumSortControls, ArtistSortControls},
};

/// The right side of the window: the tabs, and the page that is open.
#[component]
pub(super) fn Content() -> Element {
    let navigator = use_context_provider(Navigator::new);
    let tab = navigator.tab();
    let view = navigator.current();

    rsx! {
        main { class: "content",
            nav { class: "tabs",
                for each in Tab::ALL {
                    button {
                        key: "{each.label()}",
                        class: if each == tab { "tab open" } else { "tab" },
                        onclick: move |_| navigator.open_tab(each),
                        {each.label()}
                    }
                }
                // Only while a grid of artists or albums is open, at the right.
                match view {
                    View::Tab(Tab::Artists) => rsx! { ArtistSortControls {} },
                    View::Tab(Tab::Albums) => rsx! { AlbumSortControls {} },
                    View::Artist(_) => rsx! { ArtistAlbumSortControls {} },
                    _ => rsx! {},
                }
            }
            // Each page is keyed, so that opening another starts at its top.
            match navigator.current() {
                View::Tab(Tab::Artists) => rsx! { ArtistGrid {} },
                View::Tab(Tab::Albums) => rsx! { AlbumGrid {} },
                View::Tab(Tab::Playlists) => rsx! {
                    div { class: "page",
                        div { class: "status", "Playlists come in a later milestone." }
                    }
                },
                View::Tab(Tab::History) => rsx! { HistoryTab {} },
                View::Artist(dir) => rsx! { ArtistPage { key: "{dir}", dir } },
                View::Album(dir) => rsx! { AlbumPage { key: "{dir}", dir, tracklist: None } },
                View::Tracklist(dir, tracklist) => rsx! {
                    AlbumPage { key: "{tracklist}", dir, tracklist: Some(tracklist) }
                },
            }
        }
    }
}
