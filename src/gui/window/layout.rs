//! How the window is laid out: how much of the sidebar the queue takes and the sidebar's width,
//! which are saved and restored at the next launch, and which regions fit in the window.

use dioxus::prelude::*;

use crate::gui::webview::{
    LogicalSize,
    tao::event::{Event, WindowEvent},
    use_wry_event_handler,
    window,
};

use crate::gui::{components::notices::NoticeList, library::SharedSettings};
use crate::app_data::Settings;

/// How the window is laid out at its size: which breakpoints it is below, and how wide the sidebar
/// is. Each region is hidden rather than removed, so that it keeps its state, such as the pages
/// that led to the current one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WindowFit {
    /// Only the sidebar is shown, filling the window.
    pub(crate) narrow: bool,
    /// The queue is expanded, or if the window is also narrow, only the now-playing panel is shown.
    pub(crate) short: bool,
    /// The sidebar's width beside the content area, in whole pixels.
    pub(crate) sidebar: f64,
}

impl WindowFit {
    /// The narrowest that the sidebar can be, and its default width.
    pub(crate) const MIN_SIDEBAR: f64 = 360.0;
    /// The narrowest that the content area can be. Otherwise, only the sidebar is shown.
    const MIN_CONTENT: f64 = 340.0;
    /// The height of the full now-playing panel without its cover, which is as tall as the panel
    /// is wide, and a few of the queue's rows. Otherwise, the queue is expanded.
    const MIN_HEIGHT_BESIDES_COVER: f64 = 290.0;
    /// The sidebar's narrowest width, in both directions. The full panel fits, with its cover
    /// shrunk.
    pub(crate) const MIN_SIZE: LogicalSize<f64> =
        LogicalSize::new(Self::MIN_SIDEBAR, Self::MIN_SIDEBAR);

    /// How a window of a size is laid out, with the width chosen for the sidebar.
    pub(crate) fn of(size: LogicalSize<f64>, chosen: f64) -> Self {
        // No wider than half the window, so the content area keeps at least as much.
        let sidebar = chosen.min(size.width / 2.0).max(Self::MIN_SIDEBAR).round();
        let narrow = size.width < sidebar + Self::MIN_CONTENT;
        let panel = if narrow { size.width } else { sidebar };
        let short = size.height < panel + Self::MIN_HEIGHT_BESIDES_COVER;
        WindowFit { narrow, short, sidebar }
    }

    /// How the window is laid out, kept up to date as it is resized or the sidebar's width is
    /// chosen.
    pub(crate) fn use_current(chosen: ReadSignal<f64>) -> Memo<Self> {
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
    #[cfg(desktop)]
    pub(crate) fn queue_expanded(self, chosen: bool) -> bool {
        match self {
            WindowFit { short: false, .. } => chosen,
            WindowFit { narrow, short: true, .. } => !narrow,
        }
    }

    /// The classes of the app's root, which the stylesheet hides regions by. Phones use their pane's
    /// instead.
    #[cfg(desktop)]
    pub(crate) fn class(self) -> &'static str {
        match (self.narrow, self.short) {
            (false, false) => "app",
            (true, false) => "app narrow",
            (false, true) => "app short",
            (true, true) => "app narrow short",
        }
    }
}

/// How much of the sidebar the queue takes, beside the now-playing panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum QueueMode {
    /// Below the full panel.
    #[default]
    Collapsed,
    /// Taking space from the panel, which is reduced to a single row.
    Expanded,
    /// Only its header, at the bottom, with the full panel centred above it, larger. Phones only,
    /// where it's reached by swiping.
    Hidden,
}

impl QueueMode {
    const ALL: [QueueMode; 3] = [QueueMode::Collapsed, QueueMode::Expanded, QueueMode::Hidden];

    /// How it's saved.
    const fn name(self) -> &'static str {
        match self {
            QueueMode::Collapsed => "collapsed",
            QueueMode::Expanded => "expanded",
            QueueMode::Hidden => "hidden",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == value)
    }

    pub(crate) fn expanded(self) -> bool {
        self == QueueMode::Expanded
    }

    /// What the toggle in the queue's header changes it to: expanded, or collapsed if it was.
    pub(crate) fn toggled(self) -> Self {
        match self {
            QueueMode::Expanded => QueueMode::Collapsed,
            QueueMode::Collapsed | QueueMode::Hidden => QueueMode::Expanded,
        }
    }

    /// What a swipe changes it to: up takes it a step from hidden, through collapsed, to expanded,
    /// and down a step back. Beyond either end, it stays. Tested on desktops too.
    #[cfg(any(not(desktop), test))]
    pub(crate) fn swiped(self, up: bool) -> Self {
        match (self, up) {
            (QueueMode::Hidden, true) | (QueueMode::Expanded, false) => QueueMode::Collapsed,
            (QueueMode::Collapsed, true) => QueueMode::Expanded,
            (QueueMode::Collapsed, false) => QueueMode::Hidden,
            (mode, _) => mode,
        }
    }

    /// The sidebar's classes, which the stylesheet lays the panel and the queue out by.
    pub(crate) fn sidebar_class(self) -> &'static str {
        match self {
            QueueMode::Collapsed => "sidebar",
            QueueMode::Expanded => "sidebar queue-expanded",
            QueueMode::Hidden => "sidebar queue-hidden",
        }
    }

    /// Makes this the mode chosen, saving it in the background, if it changes it.
    pub(crate) fn choose(self, mut chosen: Signal<QueueMode>, settings: &SharedSettings, notices: NoticeList) {
        if self != chosen() {
            chosen.set(self);
            settings.save_later(notices, SavedLayout::QUEUE_MODE, self.name().to_owned(), "how much the queue shows");
        }
    }
}

/// The sidebar's width, which is chosen by dragging its edge. Cheap to copy.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct SidebarWidth {
    /// The width chosen, which the window can limit.
    pub(crate) chosen: Signal<f64>,
    dragging: Signal<bool>,
}

impl SidebarWidth {
    pub(crate) fn use_new(saved: f64) -> Self {
        use_hook(|| SidebarWidth { chosen: Signal::new(saved), dragging: Signal::new(false) })
    }

    pub(crate) fn dragging(self) -> bool {
        (self.dragging)()
    }

    pub(crate) fn start(mut self) {
        self.dragging.set(true);
    }

    /// Follows the pointer. The sidebar is at the left of the window, so its width is where the
    /// pointer is.
    pub(crate) fn drag_to(mut self, x: f64) {
        self.chosen.set(x);
    }

    /// Keeps the width as the window limited it, and saves it in the background.
    pub(crate) fn finish(mut self, fit: WindowFit, settings: SharedSettings, notices: NoticeList) {
        self.dragging.set(false);
        self.chosen.set(fit.sidebar);
        SavedLayout::save_sidebar_width(settings, notices, fit.sidebar);
    }
}

/// The layout that was saved, which is shared between libraries, read before the window opens.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SavedLayout {
    pub(crate) queue_mode: QueueMode,
    pub(crate) sidebar_width: f64,
}

impl SavedLayout {
    const QUEUE_MODE: &str = "queue.mode";
    /// Whether the queue was expanded, saved before the queue could be hidden, which is read if
    /// its mode wasn't saved.
    const QUEUE_EXPANDED: &str = "queue.expanded";
    const SIDEBAR_WIDTH: &str = "sidebar.width";

    /// Reads the layout that was saved, using the default for any part that wasn't or can't be
    /// read.
    pub(crate) fn load(settings: &mut Settings) -> Self {
        let mut read = |name| settings.get(name).ok().flatten();
        let queue_mode = match read(Self::QUEUE_MODE) {
            Some(mode) => QueueMode::parse(&mode),
            None => read(Self::QUEUE_EXPANDED)
                .and_then(|value| value.parse().ok())
                .map(|expanded| if expanded { QueueMode::Expanded } else { QueueMode::Collapsed }),
        };
        SavedLayout {
            queue_mode: queue_mode.unwrap_or_default(),
            sidebar_width: read(Self::SIDEBAR_WIDTH)
                .and_then(|value| value.parse().ok())
                .filter(|width: &f64| width.is_finite())
                .unwrap_or(WindowFit::MIN_SIDEBAR),
        }
    }

    /// Saves the sidebar's width, in the background.
    fn save_sidebar_width(settings: SharedSettings, notices: NoticeList, width: f64) {
        settings.save_later(notices, Self::SIDEBAR_WIDTH, width.to_string(), "the sidebar's width");
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::webview::LogicalSize;

    use super::{QueueMode, SavedLayout, WindowFit};
    use crate::{app_data::Settings, fixture::Fixture};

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

    /// Phones follow the choice alone, as each pane fills the screen.
    #[cfg(desktop)]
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
        let mut settings = Settings::open(&fixture.app_dir()).unwrap();
        for (name, value) in values {
            settings.set(name, value).unwrap();
        }
        SavedLayout::load(&mut settings)
    }

    fn parts(layout: SavedLayout) -> (QueueMode, f64) {
        (layout.queue_mode, layout.sidebar_width)
    }

    #[test]
    fn defaults_when_nothing_is_saved() {
        assert_eq!(parts(load(&[])), (QueueMode::Collapsed, 360.0));
    }

    #[test]
    fn restores_what_was_saved() {
        let layout = load(&[(SavedLayout::QUEUE_MODE, "hidden"), (SavedLayout::SIDEBAR_WIDTH, "480")]);
        assert_eq!(parts(layout), (QueueMode::Hidden, 480.0));
        for mode in QueueMode::ALL {
            assert_eq!(load(&[(SavedLayout::QUEUE_MODE, mode.name())]).queue_mode, mode);
        }
    }

    #[test]
    fn reads_whether_the_queue_was_expanded_without_a_mode() {
        assert_eq!(load(&[(SavedLayout::QUEUE_EXPANDED, "true")]).queue_mode, QueueMode::Expanded);
        assert_eq!(load(&[(SavedLayout::QUEUE_EXPANDED, "false")]).queue_mode, QueueMode::Collapsed);
        let layout = load(&[(SavedLayout::QUEUE_MODE, "hidden"), (SavedLayout::QUEUE_EXPANDED, "true")]);
        assert_eq!(layout.queue_mode, QueueMode::Hidden);
    }

    #[test]
    fn defaults_when_values_can_not_be_read() {
        let layout = load(&[(SavedLayout::QUEUE_MODE, "tall"), (SavedLayout::SIDEBAR_WIDTH, "wide")]);
        assert_eq!(parts(layout), (QueueMode::Collapsed, 360.0));
        let layout = load(&[(SavedLayout::QUEUE_EXPANDED, "1")]);
        assert_eq!(layout.queue_mode, QueueMode::Collapsed);
        let layout = load(&[(SavedLayout::SIDEBAR_WIDTH, "inf")]);
        assert_eq!(layout.sidebar_width, 360.0);
    }

    #[test]
    fn the_toggle_expands_or_collapses() {
        assert_eq!(QueueMode::Collapsed.toggled(), QueueMode::Expanded);
        assert_eq!(QueueMode::Hidden.toggled(), QueueMode::Expanded);
        assert_eq!(QueueMode::Expanded.toggled(), QueueMode::Collapsed);
    }

    #[test]
    fn swipes_step_between_modes() {
        let swipes = |mode: QueueMode| (mode.swiped(true), mode.swiped(false));
        assert_eq!(swipes(QueueMode::Hidden), (QueueMode::Collapsed, QueueMode::Hidden));
        assert_eq!(swipes(QueueMode::Collapsed), (QueueMode::Expanded, QueueMode::Hidden));
        assert_eq!(swipes(QueueMode::Expanded), (QueueMode::Expanded, QueueMode::Collapsed));
    }
}
