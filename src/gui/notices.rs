use std::fmt::Display;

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
            | player::Notice::Volume { .. }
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

/// Text with its first letter in upper case. Messages are often built from errors, whose text starts
/// in lower case, as is usual in Rust, but they are shown in sentence case.
pub(super) fn sentence_case(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl NoticeList {
    /// Adds a notice, in sentence case.
    pub(super) fn push(&mut self, level: Level, text: String) {
        let id = *self.next_id.read();
        *self.next_id.write() += 1;
        self.notices.write().push(Notice { id, level, text: sentence_case(&text) });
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

    /// A warning for each problem that a scan found. Most start with a path, which keeps its case
    /// after the prefix.
    pub(super) fn scan_problems(&mut self, problems: impl IntoIterator<Item = impl Display>) {
        for problem in problems {
            self.warn(format!("scan: {problem}"));
        }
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
                button { class: "dismiss-all", onclick: move |_| list.clear(), "Dismiss All" }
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

#[cfg(test)]
mod tests {
    use super::sentence_case;

    #[test]
    fn only_the_first_letter_is_capitalised() {
        assert_eq!(sentence_case("can't save the query: no such file"), "Can't save the query: no such file");
        assert_eq!(sentence_case("Already capitalised"), "Already capitalised");
        assert_eq!(sentence_case("éclair"), "Éclair");
        assert_eq!(sentence_case(""), "");
    }
}
