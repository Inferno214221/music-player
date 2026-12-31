use std::rc::Rc;

use dioxus::{html::geometry::PixelsVector2D, prelude::*};

use super::{components::{notices::NoticeList, search::Search}, library::LibrarySettings};
use crate::{app_data::Settings, model::{AlbumDir, ArtistDir, TrackPath}, playlist::PlaylistFile, query::QueryFile};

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
    /// A song's lyrics.
    Lyrics(LyricsSong),
}

/// The song whose lyrics are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LyricsSong {
    /// One song, whatever is playing.
    Song(TrackPath),
    /// Whichever is current, with its lyrics following it.
    Current,
}

/// Every view that led to the current one, so that Back can return to each, scrolled as it was.
/// Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct Navigator {
    /// Never empty, and always starts with a tab.
    history: Signal<Vec<View>>,
    /// How far each view in the history is scrolled, in the same order. Not a signal, as nothing
    /// is shown from it, so that scrolling doesn't show anything again.
    offsets: CopyValue<Vec<f64>>,
    /// What the open tab's grid is searched for. Navigating anywhere, Back included, clears it,
    /// and on phones hides its field.
    search: Signal<Search>,
}

impl Navigator {
    /// Starts on a tab.
    pub(super) fn new(tab: Tab) -> Self {
        Navigator {
            history: Signal::new(vec![View::Tab(tab)]),
            offsets: CopyValue::new(vec![0.0]),
            search: Signal::new(Search::default()),
        }
    }

    pub(super) fn search(self) -> ReadSignal<Search> {
        self.search.into()
    }

    pub(super) fn set_search(mut self, text: String) {
        self.search.write().set_text(text);
    }

    /// Shows or hides the search field, which only phones hide.
    #[cfg(not(desktop))]
    pub(super) fn toggle_search(mut self) {
        let toggled = self.search.peek().toggled();
        self.search.set(toggled);
    }

    fn clear_search(mut self) {
        if *self.search.peek() != Search::default() {
            self.search.set(Search::default());
        }
    }

    /// How far the current view is scrolled, or was when it was left, if it has just been returned
    /// to.
    pub(super) fn offset(self) -> f64 {
        self.offsets.read().last().copied().unwrap_or_default()
    }

    /// Follows the current view being scrolled.
    pub(super) fn scrolled(mut self, offset: f64) {
        if let Some(last) = self.offsets.write().last_mut() {
            *last = offset;
        }
    }

    pub(super) fn current(self) -> View {
        self.history.read().last().cloned().unwrap_or(View::Tab(Tab::default()))
    }

    /// How many views are in the history, which changes whenever a view is opened from another or
    /// returned to, but not when one changes to another form of itself.
    pub(super) fn depth(self) -> usize {
        self.history.read().len()
    }

    /// The tab that the current view was reached from.
    pub(super) fn tab(self) -> Tab {
        match self.history.read().first() {
            Some(View::Tab(tab)) => *tab,
            _ => Tab::default(),
        }
    }

    /// Opens a view from the current one. A searched grid is returned to unsearched, so it starts
    /// at the top, as how far it was scrolled no longer applies. The view that is already open stays
    /// as it is.
    pub(super) fn open(mut self, view: View) {
        if self.history.peek().last() == Some(&view) {
            return;
        }
        if self.search.peek().is_active() {
            self.scrolled(0.0);
        }
        self.clear_search();
        self.history.write().push(view);
        self.offsets.write().push(0.0);
    }

    /// Replaces the current view, such as with a playlist's new file once it is renamed, which
    /// starts at the top. A tab is never replaced.
    pub(super) fn replace(mut self, view: View) {
        self.clear_search();
        let mut history = self.history.write();
        let mut offsets = self.offsets.write();
        if history.len() > 1 {
            history.pop();
            offsets.pop();
        }
        history.push(view);
        offsets.push(0.0);
    }

    /// Changes the current view to another form of itself, which stays scrolled as it is.
    pub(super) fn change_current(mut self, view: View) {
        if let Some(last) = self.history.write().last_mut() {
            *last = view;
        }
    }

    /// Opens a tab, forgetting the history. The tab that is already open stays as it is scrolled.
    pub(super) fn open_tab(mut self, tab: Tab) {
        self.clear_search();
        let view = View::Tab(tab);
        if *self.history.peek() != [view.clone()] {
            self.offsets.set(vec![0.0]);
        }
        self.history.set(vec![view]);
    }

    /// Returns to the previous view, which is scrolled as it was once it is shown again.
    pub(super) fn back(mut self) {
        self.clear_search();
        let mut history = self.history.write();
        if history.len() > 1 {
            history.pop();
            self.offsets.write().pop();
        }
    }
}

/// A page of the content area, which scrolls by itself. Returning to it with Back scrolls it as it
/// was, once enough of it has been read to reach there. Until then, it is tried again whenever its
/// contents change size, such as when its rows are read, or the history reads more plays because
/// the end of those read so far is in view.
#[component]
pub(super) fn Page(#[props(default)] class: &'static str, children: Element) -> Element {
    let navigator = use_context::<Navigator>();
    // Taken as the page is made, so that a page that wasn't returned to starts at the top.
    let mut target = use_hook(|| CopyValue::new(Some(navigator.offset()).filter(|&offset| offset > 0.0)));
    let mut element = use_hook(|| CopyValue::new(None::<Rc<MountedData>>));
    let restore = move || {
        let (Some(offset), Some(element)) = (target.cloned(), element.cloned()) else { return };
        spawn(async move {
            _ = element.scroll(PixelsVector2D::new(0.0, offset), ScrollBehavior::Instant).await;
            // Short of it, the page isn't tall enough yet.
            if element.get_scroll_offset().await.is_ok_and(|reached| reached.y >= offset - 1.0) {
                target.set(None);
            }
        });
    };

    rsx! {
        div {
            class: "page {class}",
            onmounted: move |event: MountedEvent| {
                element.set(Some(event.data()));
                restore();
            },
            onscroll: move |event: ScrollEvent| navigator.scrolled(event.scroll_top()),
            div { class: "page-body", onresize: move |_| restore(), {children} }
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
