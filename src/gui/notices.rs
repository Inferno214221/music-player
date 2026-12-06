use dioxus::prelude::*;

use super::icons::{Icon, ThemeIcon};
use crate::player;

/// How serious a notice is, which decides its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    /// Something that happened as asked, such as tracks being added to a playlist.
    Info,
    /// Something that was done, but not entirely as asked, such as a track that was skipped.
    Warning,
    /// Something that failed.
    Error,
}

impl From<&player::Notice> for Level {
    fn from(notice: &player::Notice) -> Self {
        match notice {
            player::Notice::Skipped { .. } | player::Notice::Missing { .. } => Level::Warning,
            player::Notice::Seek { .. }
            | player::Notice::History { .. }
            | player::Notice::State { .. }
            | player::Notice::Device { .. } => Level::Error,
        }
    }
}

impl Level {
    fn class(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
        }
    }
}

/// Something that the user is told about, until it is dismissed.
struct Notice {
    id: u64,
    level: Level,
    text: String,
}

/// The notices that haven't been dismissed, oldest first. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct NoticeList {
    notices: Signal<Vec<Notice>>,
    next_id: CopyValue<u64>,
}

impl Default for NoticeList {
    fn default() -> Self {
        NoticeList { notices: Signal::new(Vec::new()), next_id: CopyValue::new(0) }
    }
}

impl NoticeList {
    pub(super) fn push(&mut self, level: Level, text: String) {
        let id = *self.next_id.read();
        *self.next_id.write() += 1;
        self.notices.write().push(Notice { id, level, text });
    }

    pub(super) fn info(&mut self, text: String) {
        self.push(Level::Info, text);
    }

    pub(super) fn warn(&mut self, text: String) {
        self.push(Level::Warning, text);
    }

    pub(super) fn error(&mut self, text: String) {
        self.push(Level::Error, text);
    }

    fn dismiss(&mut self, id: u64) {
        self.notices.write().retain(|notice| notice.id != id);
    }

    fn clear(&mut self) {
        self.notices.write().clear();
    }
}

#[component]
pub(super) fn Notices() -> Element {
    let mut list = use_context::<NoticeList>();
    let notices = list.notices.read();
    if notices.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "notices",
            if notices.len() > 1 {
                button { class: "dismiss-all", onclick: move |_| list.clear(), "Dismiss all" }
            }
            for notice in notices.iter() {
                div { key: "{notice.id}", class: "notice {notice.level.class()}",
                    span { "{notice.text}" }
                    button {
                        title: "Dismiss",
                        onclick: {
                            let id = notice.id;
                            move |_| list.dismiss(id)
                        },
                        ThemeIcon { icon: Icon::Close }
                    }
                }
            }
        }
    }
}
