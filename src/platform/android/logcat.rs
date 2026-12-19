//! Rust's diagnostics, sent to Android's log, as Android drops what's written to stdout and stderr:
//! warnings and errors from `tracing`, such as Dioxus's, and panics.

use std::{io, panic, thread};

use tracing::{Level, Metadata};
use tracing_subscriber::{filter::Targets, fmt::MakeWriter, layer::SubscriberExt, util::SubscriberInitExt};

use super::bridge::{self, LogPriority};

/// Sends warnings and errors from `tracing`, and panics, to Android's log. Called once, at startup.
pub fn install() {
    let filter = Targets::new()
        .with_default(Level::WARN)
        // Says that logging has started, so that its absence shows it hasn't.
        .with_target("music_player", Level::INFO)
        // Only logs a closed connection below warnings, which is needed to find why the app's view
        // sometimes stops updating when the phone is unlocked. Kept only while that is investigated.
        .with_target("dioxus_desktop::edits", Level::TRACE);
    let installed = tracing_subscriber::fmt()
        .with_max_level(Level::TRACE)
        .with_ansi(false)
        // Android's log stamps each line itself.
        .without_time()
        .with_thread_names(true)
        .with_writer(Logcat)
        .finish()
        .with(filter)
        .try_init();
    // Fails only if a subscriber is already set, which is then left as it is.
    if installed.is_ok() {
        tracing::info!("logging to logcat");
    }

    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let thread = thread::current();
        let name = thread.name().unwrap_or("unnamed");
        // Nowhere is left to report a failure to.
        let _ = bridge::log(LogPriority::Error, &format!("thread '{name}' {info}"));
        previous(info);
    }));
}

/// Gives each event a [`Line`] of its own, at the event's level.
struct Logcat;

impl Logcat {
    fn priority(level: &Level) -> LogPriority {
        if *level == Level::ERROR {
            LogPriority::Error
        } else if *level == Level::WARN {
            LogPriority::Warn
        } else if *level == Level::INFO {
            LogPriority::Info
        } else {
            LogPriority::Debug
        }
    }
}

impl<'a> MakeWriter<'a> for Logcat {
    type Writer = Line;

    fn make_writer(&'a self) -> Line {
        Line::new(LogPriority::Info)
    }

    fn make_writer_for(&'a self, metadata: &Metadata<'_>) -> Line {
        Line::new(Self::priority(metadata.level()))
    }
}

/// An event, as it's formatted, which is written to the log once whole, as it's dropped.
struct Line {
    priority: LogPriority,
    text: Vec<u8>,
}

impl Line {
    fn new(priority: LogPriority) -> Self {
        Line { priority, text: Vec::new() }
    }
}

impl io::Write for Line {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.text.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.text);
        let text = text.trim_end();
        if !text.is_empty() {
            // Nowhere is left to report a failure to.
            let _ = bridge::log(self.priority, text);
        }
    }
}
