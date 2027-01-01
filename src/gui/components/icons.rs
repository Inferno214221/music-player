//! Icons drawn in the text colour like the rest of the interface. On desktops, they come from the
//! system's icon theme. Elsewhere, the interface bundles Papirus-Dark's, from the directory that
//! `PAPIRUS_SYMBOLIC` names as the app is built, which the Android dev shell sets.

#[cfg(desktop)]
use std::{fs, path::PathBuf};

use dioxus::prelude::*;

use crate::gui::webview::{RequestAsyncResponder, use_asset_handler, wry::http::{Response, StatusCode}};
#[cfg(desktop)]
use crate::platform::{Icons, SystemIcons};

/// Declares the icons, each with its freedesktop name and what is shown without it.
macro_rules! icons {
    ($($(#[$doc:meta])* $icon:ident => $name:literal, $fallback:literal;)*) => {
        /// An icon that the interface shows.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Icon {
            $($(#[$doc])* $icon,)*
        }

        impl Icon {
            const ALL: &[Icon] = &[$(Icon::$icon),*];

            /// Its freedesktop name. Only symbolic icons are used, as they are drawn in a single
            /// colour.
            const fn name(self) -> &'static str {
                match self {
                    $(Icon::$icon => $name,)*
                }
            }

            /// What is shown instead, when no icon theme has it. An [`IconAction`] shows its name
            /// instead.
            const fn fallback(self) -> &'static str {
                match self {
                    $(Icon::$icon => $fallback,)*
                }
            }

            /// Its SVG, bundled as the app is built.
            #[cfg(not(desktop))]
            const fn bundled(self) -> &'static [u8] {
                match self {
                    $(Icon::$icon => include_bytes!(concat!(env!("PAPIRUS_SYMBOLIC"), "/", $name, ".svg")),)*
                }
            }
        }
    };
}

icons! {
    SkipBackward => "media-skip-backward-symbolic", "⏮";
    Play => "media-playback-start-symbolic", "▶";
    Pause => "media-playback-pause-symbolic", "⏸";
    SkipForward => "media-skip-forward-symbolic", "⏭";
    VolumeMuted => "audio-volume-muted-symbolic", "🔇";
    VolumeLow => "audio-volume-low-symbolic", "🔈";
    VolumeMedium => "audio-volume-medium-symbolic", "🔉";
    VolumeHigh => "audio-volume-high-symbolic", "🔊";
    Shuffle => "media-playlist-shuffle-symbolic", "🔀";
    Back => "go-previous-symbolic", "←";
    SortAscending => "view-sort-ascending-symbolic", "↑";
    SortDescending => "view-sort-descending-symbolic", "↓";
    /// Expanding the queue.
    Up => "pan-up-symbolic", "▴";
    /// Collapsing the queue.
    Down => "pan-down-symbolic", "▾";
    Decompose => "task-list-symbolic", "⇉";
    /// Dismissing or removing something, such as a notice, an image, an entry or a library.
    Close => "window-close-symbolic", "×";
    /// In place of missing artwork.
    Music => "audio-x-generic-symbolic", "♪";
    /// Enqueue, and Add Library.
    Enqueue => "list-add-symbolic", "+";
    EditInSidebar => "sidebar-show-symbolic", "◧";
    /// Add to Playlist, and creating a playlist or query.
    AddToPlaylist => "playlist-symbolic", "♫";
    Rename => "document-edit-symbolic", "✎";
    Delete => "edit-delete-symbolic", "−";
    Save => "document-save-symbolic", "↓";
    Revert => "document-revert-symbolic", "↶";
    OpenInEditor => "text-editor-symbolic", "↗";
    /// Reloading a query, and rescanning the library.
    Reload => "view-refresh-symbolic", "⟳";
    Clear => "edit-clear-all-symbolic", "⌫";
    /// Showing or hiding the settings.
    Settings => "open-menu-symbolic", "☰";
    /// Closing the library, to return to the library selection screen.
    CloseLibrary => "folder-symbolic", "🗀";
    /// Showing or hiding the search, on phones.
    Search => "system-search-symbolic", "⌕";
    /// Opening the current song's lyrics. Only recent versions of Papirus have it.
    Lyrics => "lyrics-on-symbolic", "❝";
    /// Synchronising the lyrics page with what is playing.
    Sync => "media-playback-playing-symbolic", "⇄";
    /// Showing the song's booklet page in place of its lyrics.
    BookletPage => "image-x-generic-symbolic", "▣";
    /// Showing albums' video covers.
    VideoArtwork => "multimedia-video-player-symbolic", "▷";
}

impl Icon {
    /// The name of the icon handler, which is the first part of each icon's URL.
    const HANDLER: &str = "icon";

    /// Whether it can be shown, which is cheap. Bundled icons always can.
    pub(crate) fn is_available(self) -> bool {
        #[cfg(desktop)]
        return self.file().is_some();
        #[cfg(not(desktop))]
        return true;
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|icon| icon.name() == name)
    }

    fn url(self) -> String {
        format!("/{}/{}", Self::HANDLER, self.name())
    }

    /// Its file, from the system's icons. Only called on the UI thread.
    #[cfg(desktop)]
    fn file(self) -> Option<PathBuf> {
        SystemIcons::find(self.name())
    }

    /// Serves icons, for as long as the calling component exists.
    pub(crate) fn use_handler() {
        use_asset_handler(Self::HANDLER, |request, responder| {
            let icon = request.uri().path()
                .strip_prefix(&format!("/{}/", Self::HANDLER))
                .and_then(Self::from_name);
            Self::respond(icon, responder);
        });
    }

    /// Reads the icon's file on a blocking thread, as handlers run on the UI thread.
    #[cfg(desktop)]
    fn respond(icon: Option<Self>, responder: RequestAsyncResponder) {
        let file = icon.and_then(Self::file);
        tokio::task::spawn_blocking(move || {
            let svg = file.and_then(|file| fs::read(file).ok());
            responder.respond(Self::response(svg));
        });
    }

    #[cfg(not(desktop))]
    fn respond(icon: Option<Self>, responder: RequestAsyncResponder) {
        responder.respond(Self::response(icon.map(Self::bundled)));
    }

    /// The SVG, or that there's none.
    fn response<T: From<&'static [u8]>>(svg: Option<T>) -> Response<T> {
        let response = match svg {
            Some(svg) => Response::builder().header("Content-Type", "image/svg+xml").body(svg),
            None => Response::builder().status(StatusCode::NOT_FOUND).body(T::from(&[])),
        };
        response.expect("the response is always valid")
    }
}

/// An icon, drawn in the text colour at the size of the text, or its fallback without one.
#[component]
pub(crate) fn ThemeIcon(icon: Icon) -> Element {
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
pub(crate) fn IconAction(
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
                {name}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Icon;

    #[test]
    fn every_icon_is_found_by_its_name() {
        for &icon in Icon::ALL {
            assert_eq!(Icon::from_name(icon.name()), Some(icon));
        }
        assert_eq!(Icon::from_name("../../etc/passwd"), None);
    }
}
