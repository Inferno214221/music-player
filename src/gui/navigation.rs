use dioxus::prelude::*;

use super::{library::LibrarySettings, notices::NoticeList};
use crate::{app_data::Settings, model::{AlbumDir, ArtistDir}, playlist::PlaylistFile, query::QueryFile};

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

    /// The name that it is saved as.
    pub(super) fn name(self) -> &'static str {
        match self {
            Tab::Artists => "artists",
            Tab::Albums => "albums",
            Tab::Playlists => "playlists",
            Tab::History => "history",
        }
    }

    pub(super) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.name() == name)
    }

    /// The library's setting that the last open tab is saved as.
    const SETTING: &str = "tab";

    /// The library's last open tab, or the first if none was saved or it can't be read.
    pub(super) fn load(settings: &mut Settings) -> Self {
        settings.get(Self::SETTING).ok().flatten()
            .and_then(|name| Self::from_name(&name))
            .unwrap_or_default()
    }

    /// Saves this as the library's last open tab, in the background.
    pub(super) fn save(self, settings: &LibrarySettings, notices: NoticeList) {
        settings.save_later(notices, Self::SETTING, self.name().to_owned(), "the open tab");
    }
}

/// What the content area shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum View {
    Tab(Tab),
    Artist(ArtistDir),
    /// Every track that an artist would queue, grouped by album.
    ArtistSongs(ArtistDir),
    Album(AlbumDir),
    Playlist(PlaylistFile),
    Query(QueryFile),
}

/// Every view that led to the current one, so that Back can return to each. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct Navigator {
    /// Never empty, and always starts with a tab.
    history: Signal<Vec<View>>,
}

impl Navigator {
    /// Starts on a tab.
    pub(super) fn new(tab: Tab) -> Self {
        Navigator { history: Signal::new(vec![View::Tab(tab)]) }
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

    /// Replaces the current view, such as with a playlist's new file once it is renamed. A tab is
    /// never replaced.
    pub(super) fn replace(mut self, view: View) {
        let mut history = self.history.write();
        if history.len() > 1 {
            history.pop();
        }
        history.push(view);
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

#[cfg(test)]
mod tests {
    use super::Tab;
    use crate::{app_data::Settings, fixture::Fixture};

    fn load(saved: Option<&str>) -> Tab {
        let fixture = Fixture::new();
        let mut settings = Settings::open_library(fixture.open().data_dir()).unwrap();
        if let Some(saved) = saved {
            settings.set(Tab::SETTING, saved).unwrap();
        }
        Tab::load(&mut settings)
    }

    #[test]
    fn restores_the_last_tab_or_the_first() {
        for tab in Tab::ALL {
            assert_eq!(load(Some(tab.name())), tab);
        }
        assert_eq!(load(None), Tab::Artists);
        assert_eq!(load(Some("Albums")), Tab::Artists);
    }
}
