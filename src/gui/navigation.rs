use dioxus::prelude::*;

use crate::model::{AlbumDir, ArtistDir, TracklistPath};

/// A top-level page, chosen from the tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Artists,
    Albums,
    Playlists,
    History,
}

impl Tab {
    /// Every tab, in the order shown.
    pub(super) const ALL: [Tab; 4] = [Tab::Artists, Tab::Albums, Tab::Playlists, Tab::History];

    pub(super) fn label(self) -> &'static str {
        match self {
            Tab::Artists => "Artists",
            Tab::Albums => "Albums",
            Tab::Playlists => "Playlists",
            Tab::History => "History",
        }
    }
}

/// What the content area shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum View {
    Tab(Tab),
    Artist(ArtistDir),
    Album(AlbumDir),
    /// An album's alternate tracklist.
    Tracklist(AlbumDir, TracklistPath),
}

/// Every view that led to the current one, so that Back can return to each. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct Navigator {
    /// Never empty, and always starts with a tab.
    history: Signal<Vec<View>>,
}

impl Navigator {
    pub(super) fn new() -> Self {
        Navigator { history: Signal::new(vec![View::Tab(Tab::default())]) }
    }

    pub(super) fn current(self) -> View {
        self.history.read().last().cloned().unwrap_or(View::Tab(Tab::default()))
    }

    /// The tab that the current view was reached from.
    pub(super) fn tab(self) -> Tab {
        match self.history.read().first() {
            Some(View::Tab(tab)) => *tab,
            _ => Tab::default(),
        }
    }

    pub(super) fn open(mut self, view: View) {
        self.history.write().push(view);
    }

    /// Opens a tab, forgetting the history.
    pub(super) fn open_tab(mut self, tab: Tab) {
        self.history.set(vec![View::Tab(tab)]);
    }

    pub(super) fn back(mut self) {
        let mut history = self.history.write();
        if history.len() > 1 {
            history.pop();
        }
    }
}
