use std::fmt::Display;

use dioxus::prelude::*;
use notify_rust::{Notification, Urgency};
use tokio::sync::mpsc;

use crate::player;

/// How serious a notice is, which decides its urgency and icon.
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
    /// Servers usually keep critical notifications until they are dismissed, and time out the rest.
    fn urgency(self) -> Urgency {
        match self {
            Level::Info => Urgency::Low,
            Level::Warning => Urgency::Normal,
            Level::Error => Urgency::Critical,
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Level::Info => "dialog-information",
            Level::Warning => "dialog-warning",
            Level::Error => "dialog-error",
        }
    }
}

/// Something that the user is told about, as a desktop notification.
struct Notice {
    level: Level,
    text: String,
}

impl Notice {
    /// Shows the notice, or prints it if no notification server can be reached.
    async fn show(self) {
        let shown = Notification::new()
            .appname("Music Player")
            .summary(&self.text)
            .icon(self.level.icon())
            .urgency(self.level.urgency())
            .show_async()
            .await;
        if let Err(error) = shown {
            eprintln!("{}, and can't show it as a notification: {error}", self.text);
        }
    }
}

/// Sends notices to be shown, in the order they were made. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct NoticeList(CopyValue<mpsc::UnboundedSender<Notice>>);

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
    /// Starts showing notices, for as long as the component exists.
    pub(super) fn use_new() -> Self {
        use_hook(|| {
            let (sender, mut receiver) = mpsc::unbounded_channel::<Notice>();
            spawn(async move {
                while let Some(notice) = receiver.recv().await {
                    notice.show().await;
                }
            });
            NoticeList(CopyValue::new(sender))
        })
    }

    /// Adds a notice, in sentence case.
    pub(super) fn push(&mut self, level: Level, text: String) {
        let notice = Notice { level, text: sentence_case(&text) };
        // The receiver lives as long as the window, so this only fails as the app exits.
        if let Err(mpsc::error::SendError(notice)) = self.0.read().send(notice) {
            eprintln!("{}", notice.text);
        }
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
