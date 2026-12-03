//! How the window is laid out: the last open tab and whether the queue is expanded, which are saved
//! and restored at the next launch, and which regions fit in the window.

use dioxus::{
    desktop::{
        LogicalSize,
        tao::event::{Event, WindowEvent},
        use_wry_event_handler,
        window,
    },
    prelude::*,
};

use super::{library::SharedLibrary, navigation::Tab, notices::NoticeList};
use crate::state::Settings;

/// Which of the breakpoints the window is below. Each region is hidden rather than removed, so that
/// it keeps its state, such as the pages that led to the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WindowFit {
    /// Only the sidebar is shown.
    pub(super) narrow: bool,
    /// The queue is expanded, or if the window is also narrow, only the now-playing panel is shown.
    pub(super) short: bool,
}

impl WindowFit {
    /// The smallest width with the content area, which fits it beside the sidebar at half the
    /// width of a 1920 px screen.
    const WIDTH: f64 = 700.0;
    /// The smallest height with the full now-playing panel above the queue, leaving a few of the
    /// queue's rows below the panel.
    const HEIGHT: f64 = 650.0;
    /// The sidebar's width, in both directions. The full panel fits, with its cover shrunk.
    pub(super) const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(360.0, 360.0);

    pub(super) fn of(size: LogicalSize<f64>) -> Self {
        WindowFit { narrow: size.width < Self::WIDTH, short: size.height < Self::HEIGHT }
    }

    /// The fit of the window, kept up to date as it is resized.
    pub(super) fn use_current() -> ReadSignal<Self> {
        let mut fit = use_signal(|| {
            let window = window();
            Self::of(window.inner_size().to_logical(window.scale_factor()))
        });
        use_wry_event_handler(move |event, _| {
            if let Event::WindowEvent { event: WindowEvent::Resized(size), .. } = event {
                let new = Self::of(size.to_logical(window().scale_factor()));
                // Only a change of fit renders again, not every step of a resize.
                if *fit.peek() != new {
                    fit.set(new);
                }
            }
        });
        fit.into()
    }

    /// Whether the queue is expanded, given the user's choice. While the window is short, the queue
    /// is expanded if it is shown, and otherwise hidden, leaving the full panel.
    pub(super) fn queue_expanded(self, chosen: bool) -> bool {
        match self {
            WindowFit { short: false, .. } => chosen,
            WindowFit { narrow, short: true } => !narrow,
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

/// The layout that was saved, read before the window opens.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SavedLayout {
    pub(super) tab: Tab,
    pub(super) queue_expanded: bool,
}

impl SavedLayout {
    const TAB: &str = "tab";
    const QUEUE_EXPANDED: &str = "queue.expanded";

    /// Reads the layout that was saved, using the default for any part that wasn't or can't be
    /// read.
    pub(super) fn load(settings: &mut Settings) -> Self {
        let mut read = |name| settings.get(name).ok().flatten();
        SavedLayout {
            tab: read(Self::TAB).and_then(|name| Tab::from_name(&name)).unwrap_or_default(),
            queue_expanded: read(Self::QUEUE_EXPANDED)
                .and_then(|value| value.parse().ok())
                .unwrap_or_default(),
        }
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

    use super::{SavedLayout, Tab, WindowFit};
    use crate::{fixture::Fixture, state::Settings};

    #[test]
    fn breakpoints_are_the_smallest_sizes_that_fit() {
        let fit = |width, height| WindowFit::of(LogicalSize::new(width, height));
        assert_eq!(fit(700.0, 650.0), WindowFit { narrow: false, short: false });
        assert_eq!(fit(699.0, 650.0), WindowFit { narrow: true, short: false });
        assert_eq!(fit(700.0, 649.0), WindowFit { narrow: false, short: true });
        assert_eq!(fit(699.0, 649.0), WindowFit { narrow: true, short: true });
    }

    #[test]
    fn the_queue_follows_the_choice_unless_the_window_is_short() {
        for chosen in [false, true] {
            let fits = |narrow, short| WindowFit { narrow, short }.queue_expanded(chosen);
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

    #[test]
    fn defaults_when_nothing_is_saved() {
        let layout = load(&[]);
        assert_eq!((layout.tab, layout.queue_expanded), (Tab::Artists, false));
    }

    #[test]
    fn restores_what_was_saved() {
        for tab in Tab::ALL {
            let layout = load(&[
                (SavedLayout::TAB, tab.name()),
                (SavedLayout::QUEUE_EXPANDED, "true"),
            ]);
            assert_eq!((layout.tab, layout.queue_expanded), (tab, true));
        }
    }

    #[test]
    fn defaults_when_values_can_not_be_read() {
        let layout = load(&[(SavedLayout::TAB, "Artists"), (SavedLayout::QUEUE_EXPANDED, "1")]);
        assert_eq!((layout.tab, layout.queue_expanded), (Tab::Artists, false));
    }
}
