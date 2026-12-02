use dioxus::prelude::*;

use super::grids::{AlbumGrid, ArtistGrid};

/// A top-level page, chosen from the tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Artists,
    Albums,
    Playlists,
}

impl Tab {
    /// Every tab, in the order shown.
    const ALL: [Tab; 3] = [Tab::Artists, Tab::Albums, Tab::Playlists];

    fn label(self) -> &'static str {
        match self {
            Tab::Artists => "Artists",
            Tab::Albums => "Albums",
            Tab::Playlists => "Playlists",
        }
    }
}

/// The right side of the window: the tabs, and the page that is open.
#[component]
pub(super) fn Content() -> Element {
    let mut open = use_signal(Tab::default);

    rsx! {
        main { class: "content",
            nav { class: "tabs",
                for tab in Tab::ALL {
                    button {
                        key: "{tab.label()}",
                        class: if open() == tab { "tab open" } else { "tab" },
                        onclick: move |_| open.set(tab),
                        {tab.label()}
                    }
                }
            }
            div { class: "page",
                match open() {
                    Tab::Artists => rsx! { ArtistGrid {} },
                    Tab::Albums => rsx! { AlbumGrid {} },
                    Tab::Playlists => rsx! {
                        div { class: "status", "Playlists come in a later milestone." }
                    },
                }
            }
        }
    }
}
