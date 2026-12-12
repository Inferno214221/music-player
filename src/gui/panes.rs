//! On phones, the regions that fill the screen one at a time, and the bar at the bottom that
//! switches between them. Each region is hidden rather than removed, so that it keeps its state,
//! such as the pages that led to the current one.

use dioxus::prelude::*;

/// The region that fills the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pane {
    /// The full now-playing panel.
    Playing,
    /// The queue, or the playlist being edited in its place.
    Queue,
    /// The content area, with its tabs and pages.
    #[default]
    Library,
}

impl Pane {
    /// In the order shown in the bar.
    const ALL: [Pane; 3] = [Pane::Playing, Pane::Queue, Pane::Library];

    const fn label(self) -> &'static str {
        match self {
            Pane::Playing => "Playing",
            Pane::Queue => "Queue",
            Pane::Library => "Library",
        }
    }

    /// The classes of the app's root while this is shown, which the stylesheet hides regions by.
    pub(super) const fn class(self) -> &'static str {
        match self {
            Pane::Playing => "app phone on-playing",
            Pane::Queue => "app phone on-queue",
            Pane::Library => "app phone on-library",
        }
    }
}

/// The bar at the bottom of the screen, with a tab for each pane.
#[component]
pub(super) fn PaneBar() -> Element {
    let mut shown = use_context::<Signal<Pane>>();

    rsx! {
        nav { class: "pane-bar",
            for pane in Pane::ALL {
                button {
                    class: if shown() == pane { "tab open" } else { "tab" },
                    onclick: move |_| shown.set(pane),
                    {pane.label()}
                }
            }
        }
    }
}
