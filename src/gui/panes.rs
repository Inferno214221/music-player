//! On phones, the regions that fill the screen one at a time, and the bar at the bottom that
//! switches between them. Each region is hidden rather than removed, so that it keeps its state,
//! such as the pages that led to the current one. The pane shown is saved, and shown again at the
//! next launch.

use dioxus::prelude::*;

use super::{icons::{Icon, IconAction}, library::SharedSettings, notices::NoticeList};
use crate::app_data::Settings;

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
    const SETTING: &str = "pane";

    /// The pane that was shown last, or the default if none was saved or it can't be read.
    pub(super) fn load(settings: &mut Settings) -> Self {
        let saved = settings.get(Self::SETTING).ok().flatten();
        Self::ALL.into_iter()
            .find(|pane| saved.as_deref() == Some(pane.name()))
            .unwrap_or_default()
    }

    /// Saves this as the pane shown, in the background.
    fn save(self, settings: &SharedSettings, notices: NoticeList) {
        settings.save_later(notices, Self::SETTING, self.name().to_owned(), "the pane shown");
    }

    /// How it's saved.
    const fn name(self) -> &'static str {
        match self {
            Pane::Playing => "playing",
            Pane::Queue => "queue",
            Pane::Library => "library",
        }
    }

    /// The classes of its tab in the bar, while `shown` is shown.
    fn class_in_bar(self, shown: Pane) -> &'static str {
        if self == shown { "tab open" } else { "tab" }
    }

    const fn icon(self) -> Icon {
        match self {
            Pane::Playing => Icon::Playing,
            Pane::Queue => Icon::Queue,
            Pane::Library => Icon::Library,
        }
    }

    /// Its name, which its tab is labelled with, though it shows only its icon.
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
    let settings = use_context::<SharedSettings>();
    let notices = use_context::<NoticeList>();

    rsx! {
        nav { class: "pane-bar",
            for pane in Pane::ALL {
                IconAction {
                    icon: pane.icon(),
                    name: pane.label(),
                    class: pane.class_in_bar(shown()),
                    onclick: {
                        let settings = settings.clone();
                        move |_| {
                            if shown() != pane {
                                shown.set(pane);
                                pane.save(&settings, notices);
                            }
                        }
                    },
                }
            }
        }
    }
}
