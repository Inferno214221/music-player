//! The library selection screen, shown while no library is open.

use std::path::PathBuf;

use dioxus::prelude::*;

use super::{
    icons::{Icon, IconAction, ThemeIcon},
    library_switch::LibrarySwitch,
    popup::{Popup, PopupButtons},
};

/// The libraries that the app knows, each opened by selecting it, and adding another.
#[component]
pub(super) fn LibrarySelection() -> Element {
    let switch = use_context::<LibrarySwitch>();
    let known = use_resource(move || {
        switch.track();
        switch.known()
    });
    let mut deleting = use_signal(|| None::<PathBuf>);

    rsx! {
        div { class: "library-selection",
            div { class: "library-header",
                h1 { "Libraries" }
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
            match &*known.read() {
                None => rsx! { div { class: "status", "Loading..." } },
                Some(Err(error)) => rsx! { div { class: "status", "{error}" } },
                Some(Ok(roots)) if roots.is_empty() => rsx! {
                    p { class: "detail", "Add the directory of a library, with the button above, to start." }
                },
                Some(Ok(roots)) => rsx! {
                    div { class: "library-list",
                        for root in roots.iter().cloned() {
                            LibraryRow {
                                key: "{root.display()}",
                                root,
                                ondelete: move |root| deleting.set(Some(root)),
                            }
                        }
                    }
                },
            }
            if let Some(root) = switch.opening() {
                div { class: "status", "Opening {root.display()}..." }
            }
            if let Some(root) = deleting() {
                DeleteLibraryPopup { root, onclose: move |_| deleting.set(None) }
            }
        }
    }
}

/// A library that the app knows, by its directory's name and its path. Selecting it opens it.
#[component]
fn LibraryRow(root: PathBuf, ondelete: EventHandler<PathBuf>) -> Element {
    let switch = use_context::<LibrarySwitch>();
    // Until libraries have names of their own.
    let name = root.file_name().map_or_else(|| root.display().to_string(), |name| name.display().to_string());

    rsx! {
        div {
            class: "library-row",
            onclick: {
                let root = root.clone();
                move |_| switch.open(root.clone())
            },
            div { class: "library-text",
                div { class: "library-name", "{name}" }
                div { class: "detail", "{root.display()}" }
            }
            div { class: "library-actions",
                IconAction {
                    icon: Icon::Remove,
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
                            ondelete.call(root.clone());
                        }
                    },
                }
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
