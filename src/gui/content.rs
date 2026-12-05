use dioxus::prelude::*;

use super::{
    grids::{AlbumGrid, ArtistGrid},
    history_tab::HistoryTab,
    layout::SavedLayout,
    library::SharedLibrary,
    navigation::{Navigator, Tab, View},
    notices::NoticeList,
    pages::{AlbumPage, ArtistPage, ArtistSongsPage},
    playlists::{PlaylistFilterControls, PlaylistGrid, PlaylistPage, PlaylistsTab},
    queries::QueryPage,
    sorting::{AlbumSortControls, ArtistAlbumSortControls, ArtistSortControls},
};

/// The right side of the window: the tabs, and the page that is open.
#[component]
pub(super) fn Content() -> Element {
    let navigator = use_context::<Navigator>();
    let playlists_tab = use_context_provider(PlaylistsTab::new);
    let library = use_context::<SharedLibrary>();
    let notices = use_context::<NoticeList>();
    let tab = navigator.tab();
    let view = navigator.current();

    rsx! {
        main { class: "content",
            nav { class: "tabs",
                for each in Tab::ALL {
                    button {
                        key: "{each.label()}",
                        class: if each == tab { "tab open" } else { "tab" },
                        onclick: {
                            let library = library.clone();
                            move |_| {
                                if each == Tab::Playlists {
                                    playlists_tab.reset();
                                }
                                navigator.open_tab(each);
                                SavedLayout::save_tab(library.clone(), notices, each);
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
            }
        }
    }
}
