use dioxus::prelude::*;
use notify_rust::{Notification, Urgency};
use tokio::sync::mpsc;

use crate::{library::{ProblemGroup, Subject}, player, util};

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
    /// Plain text, with a line for each detail.
    body: Option<String>,
}

impl Notice {
    /// Shows the notice, or prints it if no notification server can be reached.
    async fn show(self) {
        let mut notification = Notification::new();
        notification
            .appname("Music Player")
            .summary(&self.text)
            .icon(self.level.icon())
            .urgency(self.level.urgency());
        if let Some(body) = &self.body {
            // Servers may read the body as markup, unlike the summary.
            notification.body(&util::escape_markup(body));
        }
        if let Err(error) = notification.show_async().await {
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
        self.send(Notice { level, text: sentence_case(&text), body: None });
    }

    fn send(&self, notice: Notice) {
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

    /// A warning for each album, artist or the rest that a scan found problems with, listing them.
    pub(super) fn scan_problems(&mut self, groups: &[ProblemGroup]) {
        for ProblemGroup { subject, details } in groups {
            let count = match details.len() {
                1 => "1 problem".to_owned(),
                count => format!("{count} problems"),
            };
            let text = match subject {
                Subject::Album(album) => format!("Scan: {album}, {count}"),
                Subject::Artist(artist) => format!("Scan: {artist}, {count}"),
                Subject::Other => "Scan: other problems".to_owned(),
            };
            self.send(Notice { level: Level::Warning, text, body: Some(details.join("\n")) });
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
