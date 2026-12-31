//! The library selection screen, shown while no library is open.

use std::path::PathBuf;

use dioxus::prelude::*;

use super::LibrarySwitch;
#[cfg(desktop)]
use crate::gui::components::icons::ThemeIcon;
#[cfg(not(desktop))]
use crate::platform::{Pickers, SystemPickers};
use crate::{
    app_data::KnownLibrary,
    gui::components::{icons::{Icon, IconAction}, popup::{Popup, PopupButtons, PopupError}},
};

/// A popup over the screen, for one of its libraries.
#[derive(Clone, PartialEq)]
enum LibraryPopup {
    Rename(KnownLibrary),
    Delete(PathBuf),
}

/// The libraries that the app knows, each opened by selecting it, and adding another.
#[component]
pub(crate) fn LibrarySelection() -> Element {
    let switch = use_context::<LibrarySwitch>();
    let known = use_resource(move || {
        switch.track();
        switch.known()
    });
    let mut popup = use_signal(|| None::<LibraryPopup>);

    rsx! {
        div { class: "library-selection",
            div { class: "library-header",
                h1 { "Libraries" }
                AddLibrary {}
            }
            match &*known.read() {
                None => rsx! { div { class: "status", "Loading..." } },
                Some(Err(error)) => rsx! { div { class: "status", {error.to_owned()} } },
                Some(Ok(known)) if known.is_empty() => rsx! {
                    p { class: "detail", "Add the directory of a library, with the button above, to start." }
                },
                Some(Ok(known)) => rsx! {
                    div { class: "library-list",
                        for library in known.iter().cloned() {
                            LibraryRow {
                                key: "{library.root().display()}",
                                library,
                                onpopup: move |opened| popup.set(Some(opened)),
                            }
                        }
                    }
                },
            }
            if let Some(root) = switch.opening() {
                div { class: "status", "Opening {root.display()}..." }
            }
            match popup() {
                Some(LibraryPopup::Rename(library)) => rsx! {
                    RenameLibraryPopup { library, onclose: move |_| popup.set(None) }
                },
                Some(LibraryPopup::Delete(root)) => rsx! {
                    DeleteLibraryPopup { root, onclose: move |_| popup.set(None) }
                },
                None => rsx! {},
            }
        }
    }
}

/// A library that the app knows, by its name and its path. Selecting it opens it.
/// Adds a library, picking its directory with the webview's picker.
#[cfg(desktop)]
#[component]
fn AddLibrary() -> Element {
    let switch = use_context::<LibrarySwitch>();
    rsx! {
        // Styled like an IconAction, but a label, so that it opens the picker.
        label {
            class: "action icon-action add-library",
            title: "Add Library: pick the directory of a library to open",
            // Dioxus's own picker, which picks a directory with this.
            input {
                r#type: "file",
                directory: true,
                onchange: move |event: FormEvent| {
                    if let Some(picked) = event.files().first() {
                        switch.add(&picked.path());
                    }
                },
            }
            if Icon::Enqueue.is_available() {
                ThemeIcon { icon: Icon::Enqueue }
            } else {
                "Add Library"
            }
        }
    }
}

/// Adds a library, picking its directory with the system's picker, as the webview's gives no path.
#[cfg(not(desktop))]
#[component]
fn AddLibrary() -> Element {
    let switch = use_context::<LibrarySwitch>();
    rsx! {
        IconAction {
            icon: Icon::Enqueue,
            name: "Add Library",
            description: "pick the directory of a library to open",
            class: "action add-library",
            onclick: move |_| {
                spawn(async move {
                    if let Some(dir) = SystemPickers::pick_directory().await {
                        switch.add(&dir);
                    }
                });
            },
        }
    }
}

#[component]
fn LibraryRow(library: KnownLibrary, onpopup: EventHandler<LibraryPopup>) -> Element {
    let switch = use_context::<LibrarySwitch>();
    let root = library.root().to_owned();

    rsx! {
        div {
            class: "library-row",
            onclick: {
                let root = root.clone();
                move |_| switch.open(root.clone())
            },
            div { class: "library-text",
                div { class: "library-name", "{library.name()}" }
                div { class: "detail", "{root.display()}" }
            }
            div { class: "library-actions",
                IconAction {
                    icon: Icon::Rename,
                    name: "Rename",
                    onclick: {
                        let library = library.clone();
                        move |event: MouseEvent| {
                            event.stop_propagation();
                            onpopup.call(LibraryPopup::Rename(library.clone()));
                        }
                    },
                }
                IconAction {
                    icon: Icon::Close,
                    name: "Remove",
                    description: "forget the library, keeping its files",
                    onclick: {
                        let root = root.clone();
                        move |event: MouseEvent| {
                            event.stop_propagation();
                            switch.forget(root.clone(), false);
                        }
                    },
                }
                IconAction {
                    icon: Icon::Delete,
                    name: "Delete",
                    description: "forget the library, and delete its .music-player directory",
                    onclick: {
                        let root = root.clone();
                        move |event: MouseEvent| {
                            event.stop_propagation();
                            onpopup.call(LibraryPopup::Delete(root.clone()));
                        }
                    },
                }
            }
        }
    }
}

/// Names a library. An empty name calls it by its directory's name again.
#[component]
fn RenameLibraryPopup(library: KnownLibrary, onclose: EventHandler) -> Element {
    let switch = use_context::<LibrarySwitch>();
    let mut name = use_signal(|| library.name().into_owned());
    let mut error = use_signal(|| None::<String>);
    let placeholder = KnownLibrary::default_name(library.root()).into_owned();

    rsx! {
        // The name's field takes focus instead of the popup.
        Popup { title: "Rename Library".to_owned(), oncancel: onclose, focused_field: true,
            form {
                class: "popup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    let root = library.root().to_owned();
                    spawn(async move {
                        match switch.rename(root, name()).await {
                            Ok(()) => onclose.call(()),
                            Err(failed) => error.set(Some(failed)),
                        }
                    });
                },
                input {
                    r#type: "text",
                    // Shown while it's empty, which is what it would be called.
                    placeholder,
                    value: name,
                    autofocus: true,
                    oninput: move |event| {
                        name.set(event.value());
                        error.set(None);
                    },
                }
                PopupError { error: error() }
                PopupButtons { confirm: "Rename", oncancel: onclose }
            }
        }
    }
}

/// Asks before deleting a library's files.
#[component]
fn DeleteLibraryPopup(root: PathBuf, onclose: EventHandler) -> Element {
    let switch = use_context::<LibrarySwitch>();

    rsx! {
        Popup { title: "Delete Library".to_owned(), oncancel: onclose,
            form {
                class: "popup-form",
                onsubmit: {
                    let root = root.clone();
                    move |event: FormEvent| {
                        event.prevent_default();
                        switch.forget(root.clone(), true);
                        onclose.call(());
                    }
                },
                p {
                    "The library at {root.display()} will be forgotten, and its .music-player directory deleted, "
                    "with its history, playlists, queries and saved queue. Its music is kept. This can't be undone."
                }
                PopupButtons { confirm: "Delete", oncancel: onclose }
            }
        }
    }
}
