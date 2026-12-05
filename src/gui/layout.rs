//! How the window is laid out: the last open tab, whether the queue is expanded, the sidebar's
//! width and which playlists are shown, which are saved and restored at the next launch, and which
//! regions fit in the window.

use dioxus::{
    desktop::{
        LogicalSize,
        tao::event::{Event, WindowEvent},
        use_wry_event_handler,
        window,
    },
    prelude::*,
};

use super::{library::SharedLibrary, navigation::Tab, notices::NoticeList, playlists::PlaylistFilter};
use crate::state::Settings;

/// How the window is laid out at its size: which breakpoints it is below, and how wide the sidebar
/// is. Each region is hidden rather than removed, so that it keeps its state, such as the pages
/// that led to the current one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WindowFit {
    /// Only the sidebar is shown, filling the window.
    pub(super) narrow: bool,
    /// The queue is expanded, or if the window is also narrow, only the now-playing panel is shown.
    pub(super) short: bool,
    /// The sidebar's width beside the content area, in whole pixels.
    pub(super) sidebar: f64,
}

impl WindowFit {
    /// The narrowest that the sidebar can be, and its default width.
    pub(super) const MIN_SIDEBAR: f64 = 360.0;
    /// The narrowest that the content area can be. Otherwise, only the sidebar is shown.
    const MIN_CONTENT: f64 = 340.0;
    /// The height of the full now-playing panel without its cover, which is as tall as the panel
    /// is wide, and a few of the queue's rows. Otherwise, the queue is expanded.
    const MIN_HEIGHT_BESIDES_COVER: f64 = 290.0;
    /// The sidebar's narrowest width, in both directions. The full panel fits, with its cover
    /// shrunk.
    pub(super) const MIN_SIZE: LogicalSize<f64> =
        LogicalSize::new(Self::MIN_SIDEBAR, Self::MIN_SIDEBAR);

    /// How a window of a size is laid out, with the width chosen for the sidebar.
    pub(super) fn of(size: LogicalSize<f64>, chosen: f64) -> Self {
        // No wider than half the window, so the content area keeps at least as much.
        let sidebar = chosen.min(size.width / 2.0).max(Self::MIN_SIDEBAR).round();
        let narrow = size.width < sidebar + Self::MIN_CONTENT;
        let panel = if narrow { size.width } else { sidebar };
        let short = size.height < panel + Self::MIN_HEIGHT_BESIDES_COVER;
        WindowFit { narrow, short, sidebar }
    }

    /// How the window is laid out, kept up to date as it is resized or the sidebar's width is
    /// chosen.
    pub(super) fn use_current(chosen: ReadSignal<f64>) -> Memo<Self> {
        let mut size = use_signal(|| {
            let window = window();
            window.inner_size().to_logical(window.scale_factor())
        });
        use_wry_event_handler(move |event, _| {
            if let Event::WindowEvent { event: WindowEvent::Resized(new), .. } = event {
                size.set(new.to_logical(window().scale_factor()));
            }
        });
        // Only a change of layout renders again, not every step of a resize.
        use_memo(move || Self::of(size(), chosen()))
    }

    /// Whether the queue is expanded, given the user's choice. While the window is short, the queue
    /// is expanded if it is shown, and otherwise hidden, leaving the full panel.
    pub(super) fn queue_expanded(self, chosen: bool) -> bool {
        match self {
            WindowFit { short: false, .. } => chosen,
            WindowFit { narrow, short: true, .. } => !narrow,
        }
    }

    /// The classes of the app's root, which the stylesheet hides regions by.
    pub(super) fn class(self) -> &'static str {
        match (self.narrow, self.short) {
            (false, false) => "app",
            (true, false) => "app narrow",
            (false, true) => "app short",
            (true, true) => "app narrow short",
        }
    }
}

/// The sidebar's width, which is chosen by dragging its edge. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct SidebarWidth {
    /// The width chosen, which the window can limit.
    pub(super) chosen: Signal<f64>,
    dragging: Signal<bool>,
}

impl SidebarWidth {
    pub(super) fn use_new(saved: f64) -> Self {
        use_hook(|| SidebarWidth { chosen: Signal::new(saved), dragging: Signal::new(false) })
    }

    pub(super) fn dragging(self) -> bool {
        (self.dragging)()
    }

    pub(super) fn start(mut self) {
        self.dragging.set(true);
    }

    /// Follows the pointer. The sidebar is at the left of the window, so its width is where the
    /// pointer is.
    pub(super) fn drag_to(mut self, x: f64) {
        self.chosen.set(x);
    }

    /// Keeps the width as the window limited it, and saves it in the background.
    pub(super) fn finish(mut self, fit: WindowFit, library: SharedLibrary, notices: NoticeList) {
        self.dragging.set(false);
        self.chosen.set(fit.sidebar);
        SavedLayout::save_sidebar_width(library, notices, fit.sidebar);
    }
}

/// The layout that was saved, read before the window opens.
#[derive(Debug, Clone, Copy)]
pub(super) struct SavedLayout {
    pub(super) tab: Tab,
    pub(super) queue_expanded: bool,
    pub(super) sidebar_width: f64,
    pub(super) playlist_filter: PlaylistFilter,
}

impl SavedLayout {
    const TAB: &str = "tab";
    const QUEUE_EXPANDED: &str = "queue.expanded";
    const SIDEBAR_WIDTH: &str = "sidebar.width";
    const PLAYLIST_FILTER: &str = "playlists.filter";

    /// Reads the layout that was saved, using the default for any part that wasn't or can't be
    /// read.
    pub(super) fn load(settings: &mut Settings) -> Self {
        let mut read = |name| settings.get(name).ok().flatten();
        SavedLayout {
            tab: read(Self::TAB).and_then(|name| Tab::from_name(&name)).unwrap_or_default(),
            queue_expanded: read(Self::QUEUE_EXPANDED)
                .and_then(|value| value.parse().ok())
                .unwrap_or_default(),
            sidebar_width: read(Self::SIDEBAR_WIDTH)
                .and_then(|value| value.parse().ok())
                .filter(|width: &f64| width.is_finite())
                .unwrap_or(WindowFit::MIN_SIDEBAR),
            playlist_filter: read(Self::PLAYLIST_FILTER)
                .and_then(|name| PlaylistFilter::from_name(&name))
                .unwrap_or_default(),
        }
    }

    /// Saves which playlists are shown, in the background.
    pub(super) fn save_playlist_filter(
        library: SharedLibrary,
        notices: NoticeList,
        filter: PlaylistFilter,
    ) {
        let what = "which playlists are shown";
        Self::save(library, notices, Self::PLAYLIST_FILTER, filter.name().to_owned(), what);
    }

    /// Saves the tab that was opened, in the background.
    pub(super) fn save_tab(library: SharedLibrary, notices: NoticeList, tab: Tab) {
        Self::save(library, notices, Self::TAB, tab.name().to_owned(), "the open tab");
    }

    /// Saves whether the queue is expanded, in the background.
    pub(super) fn save_queue_expanded(library: SharedLibrary, notices: NoticeList, expanded: bool) {
        let what = "whether the queue is expanded";
        Self::save(library, notices, Self::QUEUE_EXPANDED, expanded.to_string(), what);
    }

    /// Saves the sidebar's width, in the background.
    fn save_sidebar_width(library: SharedLibrary, notices: NoticeList, width: f64) {
        let what = "the sidebar's width";
        Self::save(library, notices, Self::SIDEBAR_WIDTH, width.to_string(), what);
    }

    fn save(
        library: SharedLibrary,
        mut notices: NoticeList,
        name: &'static str,
        value: String,
        what: &'static str,
    ) {
        spawn(async move {
            if let Err(error) = library.save_setting(name.to_owned(), value).await {
                notices.push(format!("can't save {what}: {error}"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use dioxus::desktop::LogicalSize;

    use super::{PlaylistFilter, SavedLayout, Tab, WindowFit};
    use crate::{fixture::Fixture, state::Settings};

    fn fit(width: f64, height: f64, sidebar: f64) -> (bool, bool, f64) {
        let fit = WindowFit::of(LogicalSize::new(width, height), sidebar);
        (fit.narrow, fit.short, fit.sidebar)
    }

    #[test]
    fn breakpoints_are_the_smallest_sizes_that_fit() {
        assert_eq!(fit(700.0, 650.0, 360.0), (false, false, 360.0));
        assert_eq!(fit(699.0, 650.0, 360.0), (true, true, 360.0));
        assert_eq!(fit(700.0, 649.0, 360.0), (false, true, 360.0));
        // Narrow, the panel is as wide as the window, so its cover is taller.
        assert_eq!(fit(699.0, 989.0, 360.0), (true, false, 360.0));
        assert_eq!(fit(699.0, 988.0, 360.0), (true, true, 360.0));
    }

    #[test]
    fn the_sidebar_is_limited_by_the_window() {
        assert_eq!(fit(1200.0, 900.0, 500.4), (false, false, 500.0));
        assert_eq!(fit(1200.0, 900.0, 800.0), (false, false, 600.0));
        assert_eq!(fit(1200.0, 900.0, 100.0), (false, false, 360.0));
    }

    #[test]
    fn a_wider_sidebar_needs_a_taller_window() {
        assert_eq!(fit(1200.0, 790.0, 500.0), (false, false, 500.0));
        assert_eq!(fit(1200.0, 789.0, 500.0), (false, true, 500.0));
    }

    #[test]
    fn the_queue_follows_the_choice_unless_the_window_is_short() {
        for chosen in [false, true] {
            let fits = |narrow, short| {
                WindowFit { narrow, short, sidebar: WindowFit::MIN_SIDEBAR }.queue_expanded(chosen)
            };
            assert_eq!(fits(false, false), chosen);
            assert_eq!(fits(true, false), chosen);
            assert!(fits(false, true));
            assert!(!fits(true, true));
        }
    }

    fn load(values: &[(&str, &str)]) -> SavedLayout {
        let fixture = Fixture::new();
        let library = fixture.open();
        let mut settings = Settings::open(library.data_dir()).unwrap();
        for (name, value) in values {
            settings.set(name, value).unwrap();
        }
        SavedLayout::load(&mut settings)
    }

    fn parts(layout: SavedLayout) -> (Tab, bool, f64, PlaylistFilter) {
        (layout.tab, layout.queue_expanded, layout.sidebar_width, layout.playlist_filter)
    }

    #[test]
    fn defaults_when_nothing_is_saved() {
        assert_eq!(parts(load(&[])), (Tab::Artists, false, 360.0, PlaylistFilter::All));
    }

    #[test]
    fn restores_what_was_saved() {
        for (tab, filter) in Tab::ALL.into_iter().zip(PlaylistFilter::ALL.into_iter().cycle()) {
            let layout = load(&[
                (SavedLayout::TAB, tab.name()),
                (SavedLayout::QUEUE_EXPANDED, "true"),
                (SavedLayout::SIDEBAR_WIDTH, "480"),
                (SavedLayout::PLAYLIST_FILTER, filter.name()),
            ]);
            assert_eq!(parts(layout), (tab, true, 480.0, filter));
        }
    }

    #[test]
    fn defaults_when_values_can_not_be_read() {
        let layout = load(&[
            (SavedLayout::TAB, "Artists"),
            (SavedLayout::QUEUE_EXPANDED, "1"),
            (SavedLayout::SIDEBAR_WIDTH, "wide"),
            (SavedLayout::PLAYLIST_FILTER, "Lists"),
        ]);
        assert_eq!(parts(layout), (Tab::Artists, false, 360.0, PlaylistFilter::All));
        let layout = load(&[(SavedLayout::SIDEBAR_WIDTH, "inf")]);
        assert_eq!(layout.sidebar_width, 360.0);
    }
}
