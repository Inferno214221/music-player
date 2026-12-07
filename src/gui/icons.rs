//! Icons from the system's icon theme, drawn in the text colour like the rest of the interface.

use std::{fs, path::PathBuf};

use dioxus::{
    desktop::{
        RequestAsyncResponder,
        use_asset_handler,
        wry::http::{Response, StatusCode},
    },
    prelude::*,
};
use gtk::{IconLookupFlags, IconTheme, prelude::IconThemeExt};

/// An icon that the interface shows, from the system's icon theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    SkipBackward,
    Play,
    Pause,
    SkipForward,
    Stop,
    VolumeMuted,
    VolumeLow,
    VolumeMedium,
    VolumeHigh,
    Shuffle,
    Back,
    SortAscending,
    SortDescending,
    /// Expanding the queue.
    Up,
    /// Collapsing the queue.
    Down,
    Decompose,
    /// Removing an entry.
    Remove,
    /// Dismissing or removing something, such as a notice or an image.
    Close,
    /// In place of missing artwork.
    Music,
    /// Enqueue, and Add Library.
    Enqueue,
    EditInSidebar,
    Rename,
    Delete,
    Save,
    Revert,
    OpenInEditor,
    /// Reloading a query, and rescanning the library.
    Reload,
    Clear,
    /// Showing or hiding the settings.
    Settings,
    /// Switching between the album directory's cover and the embedded one.
    Cover,
    /// Closing the library, to return to the library selection screen.
    CloseLibrary,
}

impl Icon {
    const ALL: [Icon; 31] = [
        Icon::SkipBackward,
        Icon::Play,
        Icon::Pause,
        Icon::SkipForward,
        Icon::Stop,
        Icon::VolumeMuted,
        Icon::VolumeLow,
        Icon::VolumeMedium,
        Icon::VolumeHigh,
        Icon::Shuffle,
        Icon::Back,
        Icon::SortAscending,
        Icon::SortDescending,
        Icon::Up,
        Icon::Down,
        Icon::Decompose,
        Icon::Remove,
        Icon::Close,
        Icon::Music,
        Icon::Enqueue,
        Icon::EditInSidebar,
        Icon::Rename,
        Icon::Delete,
        Icon::Save,
        Icon::Revert,
        Icon::OpenInEditor,
        Icon::Reload,
        Icon::Clear,
        Icon::Settings,
        Icon::Cover,
        Icon::CloseLibrary,
    ];

    /// The name of the icon handler, which is the first part of each icon's URL.
    const HANDLER: &str = "icon";

    /// Its freedesktop name. Only symbolic icons are used, as they are drawn in a single colour.
    const fn name(self) -> &'static str {
        match self {
            Icon::SkipBackward => "media-skip-backward-symbolic",
            Icon::Play => "media-playback-start-symbolic",
            Icon::Pause => "media-playback-pause-symbolic",
            Icon::SkipForward => "media-skip-forward-symbolic",
            Icon::Stop => "media-playback-stop-symbolic",
            Icon::VolumeMuted => "audio-volume-muted-symbolic",
            Icon::VolumeLow => "audio-volume-low-symbolic",
            Icon::VolumeMedium => "audio-volume-medium-symbolic",
            Icon::VolumeHigh => "audio-volume-high-symbolic",
            Icon::Shuffle => "media-playlist-shuffle-symbolic",
            Icon::Back => "go-previous-symbolic",
            Icon::SortAscending => "view-sort-ascending-symbolic",
            Icon::SortDescending => "view-sort-descending-symbolic",
            Icon::Up => "pan-up-symbolic",
            Icon::Down => "pan-down-symbolic",
            Icon::Decompose => "view-list-symbolic",
            Icon::Remove => "list-remove-symbolic",
            Icon::Close => "window-close-symbolic",
            Icon::Music => "audio-x-generic-symbolic",
            Icon::Enqueue => "list-add-symbolic",
            Icon::EditInSidebar => "sidebar-show-symbolic",
            Icon::Rename => "document-edit-symbolic",
            Icon::Delete => "edit-delete-symbolic",
            Icon::Save => "document-save-symbolic",
            Icon::Revert => "document-revert-symbolic",
            Icon::OpenInEditor => "text-editor-symbolic",
            Icon::Reload => "view-refresh-symbolic",
            Icon::Clear => "edit-clear-all-symbolic",
            Icon::Settings => "open-menu-symbolic",
            Icon::Cover => "image-x-generic-symbolic",
            Icon::CloseLibrary => "folder-symbolic",
        }
    }

    /// What is shown instead, when no icon theme has it. An [`IconAction`] shows its name instead.
    const fn fallback(self) -> &'static str {
        match self {
            Icon::SkipBackward => "⏮",
            Icon::Play => "▶",
            Icon::Pause => "⏸",
            Icon::SkipForward => "⏭",
            Icon::Stop => "⏹",
            Icon::VolumeMuted => "🔇",
            Icon::VolumeLow => "🔈",
            Icon::VolumeMedium => "🔉",
            Icon::VolumeHigh => "🔊",
            Icon::Shuffle => "🔀",
            Icon::Back => "←",
            Icon::SortAscending => "↑",
            Icon::SortDescending => "↓",
            Icon::Up => "▴",
            Icon::Down => "▾",
            Icon::Decompose => "⇉",
            Icon::Remove | Icon::Close => "×",
            Icon::Music => "♪",
            Icon::Enqueue => "+",
            Icon::EditInSidebar => "◧",
            Icon::Rename => "✎",
            Icon::Delete => "−",
            Icon::Save => "↓",
            Icon::Revert => "↶",
            Icon::OpenInEditor => "↗",
            Icon::Reload => "⟳",
            Icon::Clear => "⌫",
            Icon::Settings => "☰",
            Icon::Cover => "▣",
            Icon::CloseLibrary => "🗀",
        }
    }

    /// Whether an icon theme has it. GTK keeps what it looked up, so this is cheap.
    pub(super) fn is_available(self) -> bool {
        self.file().is_some()
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|icon| icon.name() == name)
    }

    fn url(self) -> String {
        format!("/{}/{}", Self::HANDLER, self.name())
    }

    /// Its file, from the system's icon theme or those it inherits from. Only called on the UI
    /// thread, as GTK requires.
    fn file(self) -> Option<PathBuf> {
        // The size only chooses between files, and symbolic icons are scalable.
        IconTheme::default()?
            .lookup_icon(self.name(), 16, IconLookupFlags::FORCE_SVG)?
            .filename()
    }

    /// Serves icons, for as long as the calling component exists.
    pub(super) fn use_handler() {
        use_asset_handler(Self::HANDLER, |request, responder| {
            let file = request.uri().path()
                .strip_prefix(&format!("/{}/", Self::HANDLER))
                .and_then(Self::from_name)
                .and_then(Self::file);
            Self::respond(file, responder);
        });
    }

    fn respond(file: Option<PathBuf>, responder: RequestAsyncResponder) {
        // Handlers run on the UI thread, so reading the file must not.
        tokio::task::spawn_blocking(move || {
            let response = match file.and_then(|file| fs::read(file).ok()) {
                Some(bytes) => Response::builder().header("Content-Type", "image/svg+xml").body(bytes),
                None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
            };
            responder.respond(response.expect("the response is always valid"));
        });
    }
}

/// An icon, drawn in the text colour at the size of the text, or its fallback without one.
#[component]
pub(super) fn ThemeIcon(icon: Icon) -> Element {
    // Looked up here as well as when it's served, so that a missing icon shows its fallback rather
    // than nothing.
    if icon.is_available() {
        rsx! { span { class: "icon", style: "--icon: url({icon.url()})" } }
    } else {
        rsx! { span { class: "icon-fallback", {icon.fallback()} } }
    }
}

/// An action shown as its icon, with its name and any description as its tooltip, such as "Save:
/// save the SQL, then run it". Without the icon, its name is shown instead.
#[component]
pub(super) fn IconAction(
    icon: Icon,
    #[props(into)] name: String,
    /// Starts in lower case, as it follows the name.
    description: Option<&'static str>,
    #[props(default = "action")] class: &'static str,
    #[props(default)] disabled: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    let title = match description {
        Some(description) => format!("{name}: {description}"),
        None => name.clone(),
    };
    rsx! {
        button {
            class: "{class} icon-action",
            disabled,
            title,
            onclick: move |event| onclick.call(event),
            if icon.is_available() {
                ThemeIcon { icon }
            } else {
                "{name}"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Icon;

    #[test]
    fn every_icon_is_found_by_its_name() {
        for icon in Icon::ALL {
            assert_eq!(Icon::from_name(icon.name()), Some(icon));
        }
        assert_eq!(Icon::from_name("../../etc/passwd"), None);
    }
}
