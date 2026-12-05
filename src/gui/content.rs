use dioxus::prelude::*;

use super::{
    grids::{AlbumGrid, ArtistGrid},
    history_tab::HistoryTab,
    layout::SavedLayout,
    library::SharedLibrary,
    navigation::{Navigator, Tab, View},
    notices::NoticeList,
    pages::{AlbumPage, ArtistPage},
    playlists::{PlaylistFilterControls, PlaylistGrid, PlaylistPage, ShownPlaylists},
    sorting::{AlbumSortControls, ArtistAlbumSortControls, ArtistSortControls},
};

/// The right side of the window: the tabs, and the page that is open.
#[component]
pub(super) fn Content() -> Element {
    let saved = use_context::<SavedLayout>();
    let navigator = use_context_provider(|| Navigator::new(saved.tab));
    let shown_playlists = use_context_provider(ShownPlaylists::new);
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
                                    shown_playlists.reset();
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
                    View::Artist(_) => rsx! { ArtistAlbumSortControls {} },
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
                View::Album(dir) => rsx! { AlbumPage { key: "{dir}", dir, tracklist: None } },
                View::Tracklist(dir, tracklist) => rsx! {
                    AlbumPage { key: "{tracklist}", dir, tracklist: Some(tracklist) }
                },
                View::Playlist(file) => rsx! {
                    PlaylistPage { key: "{file.is_set()}/{file}", file }
                },
            }
        }
    }
}
