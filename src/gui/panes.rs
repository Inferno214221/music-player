//! On phones, the sidebar and the content area side by side, each filling the screen, as on
//! desktops. Swiping sideways scrolls between them, snapping to whichever is more than half shown,
//! and the one shown is saved, and shown again at the next launch. Swiping the now-playing panel up
//! or down steps the queue between hidden, collapsed and expanded.

use std::rc::Rc;

use dioxus::{core::spawn_forever, prelude::*};

use super::{
    back::BackStack,
    components::notices::NoticeList,
    layout::QueueMode,
    library::SharedSettings,
    navigation::Navigator,
};
use crate::app_data::Settings;

/// The pane that fills the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pane {
    /// The now-playing panel and the queue.
    Sidebar,
    /// The content area, with its tabs and pages.
    #[default]
    Content,
}

impl Pane {
    const ALL: [Pane; 2] = [Pane::Sidebar, Pane::Content];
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
            Pane::Sidebar => "sidebar",
            Pane::Content => "content",
        }
    }

    /// The pane that a scroll position shows, in the container of both, once it has snapped.
    fn at(scroll: &ScrollData) -> Self {
        if scroll.scroll_left() * 2.0 < f64::from(scroll.client_width()) {
            Pane::Sidebar
        } else {
            Pane::Content
        }
    }
}

/// Which pane is shown, which is saved whenever it changes. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct Panes {
    shown: CopyValue<Pane>,
    /// The content area, once it's mounted.
    content: CopyValue<Option<Rc<MountedData>>>,
    settings: CopyValue<SharedSettings>,
    notices: NoticeList,
}

impl Panes {
    /// Starts at the pane that was saved, which is in the context.
    pub(super) fn use_new() -> Self {
        let saved = use_context::<Pane>();
        let settings = use_context::<SharedSettings>();
        let notices = use_context::<NoticeList>();
        use_hook(|| Panes {
            shown: CopyValue::new(saved),
            content: CopyValue::new(None),
            settings: CopyValue::new(settings),
            notices,
        })
    }

    pub(super) fn shown(self) -> Pane {
        self.shown.cloned()
    }

    /// Follows the end of a scroll of the container of both panes, once it has snapped.
    pub(super) fn scrolled(mut self, event: &ScrollEvent) {
        let pane = Pane::at(&event.data());
        if pane != self.shown.cloned() {
            self.shown.set(pane);
            pane.save(&self.settings.read(), self.notices);
        }
    }

    /// Scrolls to the content area as it's mounted, if it's the pane shown, as the container of
    /// both starts at the sidebar. It's mounted again after a rescan.
    pub(super) fn content_mounted(mut self, event: MountedEvent) {
        self.content.set(Some(event.data()));
        if self.shown.cloned() == Pane::Content {
            self.scroll_to_content(ScrollBehavior::Instant);
        }
    }

    /// Scrolls to the content area, such as when something on the sidebar opens a page. It's saved
    /// as the pane shown once the scroll ends, as after a swipe.
    pub(super) fn show_content(self) {
        self.scroll_to_content(ScrollBehavior::Smooth);
    }

    /// This continues even if what asked, such as the menu, closes.
    fn scroll_to_content(self, behavior: ScrollBehavior) {
        if let Some(content) = self.content.cloned() {
            spawn_forever(async move {
                _ = content.scroll_to(behavior).await;
            });
        }
    }
}

/// Handles Back for the library that is open, after any popup: the content area goes back a page,
/// and the sidebar's pane collapses the queue, whether it was expanded or hidden. Either does
/// nothing if it can't.
pub(super) fn use_library_back(queue_mode: Signal<QueueMode>) {
    let panes = use_context::<Panes>();
    let navigator = use_context::<Navigator>();
    let settings = use_context::<SharedSettings>();
    let notices = use_context::<NoticeList>();
    BackStack::use_handler(move |()| match panes.shown() {
        Pane::Content => navigator.back(),
        Pane::Sidebar => QueueMode::Collapsed.choose(queue_mode, &settings, notices),
    });
}

/// The least distance, in pixels, that a swipe moves to count.
const SWIPE_DISTANCE: f64 = 40.0;

/// Swiping its children up or down steps the queue's mode, once the finger lifts. Its element takes
/// no space of its own.
#[component]
pub(super) fn QueueSwipe(mode: Signal<QueueMode>, children: Element) -> Element {
    let mut start = use_signal(|| None::<(f64, f64)>);
    let settings = use_context::<SharedSettings>();
    let notices = use_context::<NoticeList>();
    let point = |touches: Vec<TouchPoint>| {
        touches.first().map(|touch| {
            let point = touch.client_coordinates();
            (point.x, point.y)
        })
    };

    rsx! {
        div {
            class: "queue-swipe",
            ontouchstart: move |event| start.set(point(event.touches())),
            ontouchcancel: move |_| start.set(None),
            ontouchend: move |event| {
                let (Some((x, y)), Some((to_x, to_y))) = (start.take(), point(event.touches_changed())) else {
                    return;
                };
                let (across, down) = (to_x - x, to_y - y);
                // Mostly vertical, as sideways swipes go between the panes.
                if down.abs() < SWIPE_DISTANCE || down.abs() < across.abs() {
                    return;
                }
                mode().swiped(down < 0.0).choose(mode, &settings, notices);
            },
            {children}
        }
    }
}
