//! The last open tab and whether the queue is expanded, which are saved and restored at the next
//! launch.

use dioxus::prelude::*;

use super::{library::SharedLibrary, navigation::Tab, notices::NoticeList};
use crate::state::Settings;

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
    use super::{SavedLayout, Tab};
    use crate::{fixture::Fixture, state::Settings};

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
