//! Linux, through the freedesktop specifications: MPRIS, StatusNotifierItem, notifications, icon
//! themes and the XDG base directories.

mod mpris;
mod tray;

use std::{env, io, path::{Path, PathBuf}, process::Command, thread};

use gtk::{IconLookupFlags, IconTheme, prelude::IconThemeExt};
use notify_rust::{Notification, Urgency};

use super::{Files, Icons, Level, Notifier};
use crate::util;

pub use mpris::Mpris;
pub use tray::StatusNotifierTray;

/// Notifications through the freedesktop notification service, on D-Bus.
pub struct FreedesktopNotifier;

impl FreedesktopNotifier {
    /// Servers usually keep critical notifications until they are dismissed, and time out the rest.
    fn urgency(level: Level) -> Urgency {
        match level {
            Level::Info => Urgency::Low,
            Level::Warning => Urgency::Normal,
            Level::Error => Urgency::Critical,
        }
    }

    fn icon(level: Level) -> &'static str {
        match level {
            Level::Info => "dialog-information",
            Level::Warning => "dialog-warning",
            Level::Error => "dialog-error",
        }
    }
}

impl Notifier for FreedesktopNotifier {
    type Error = notify_rust::error::Error;

    async fn show(level: Level, summary: &str, body: Option<&str>) -> Result<(), Self::Error> {
        let mut notification = Notification::new();
        notification
            .appname("Music Player")
            .summary(summary)
            .icon(Self::icon(level))
            .urgency(Self::urgency(level));
        if let Some(body) = body {
            // Servers may read the body as markup, unlike the summary.
            notification.body(&util::escape_markup(body));
        }
        notification.show_async().await.map(|_| ())
    }
}

/// The system's icon theme, through GTK.
pub struct GtkIconTheme;

impl Icons for GtkIconTheme {
    /// From the theme or those it inherits from. GTK keeps what it looked up, so this is cheap.
    fn find(name: &str) -> Option<PathBuf> {
        // The size only chooses between files, and symbolic icons are scalable.
        IconTheme::default()?
            .lookup_icon(name, 16, IconLookupFlags::FORCE_SVG)?
            .filename()
    }
}

/// The XDG base directories, and `xdg-open`.
pub struct Xdg;

impl Files for Xdg {
    /// `$XDG_DATA_HOME`, or `~/.local/share` without it.
    fn data_home() -> Option<PathBuf> {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            // The specification says to ignore relative paths.
            .filter(|path| path.is_absolute())
            .or_else(|| env::home_dir().map(|home| home.join(".local/share")))
    }

    /// Nothing waits for it, except a thread that collects it once it exits.
    fn open(path: &Path) -> io::Result<()> {
        let mut child = Command::new("xdg-open").arg(path).spawn()?;
        thread::spawn(move || child.wait());
        Ok(())
    }
}
