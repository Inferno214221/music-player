//! Popups over the window, which ask for something before it is done.

use dioxus::prelude::*;

/// A popup with a title, over the rest of the window, which is dimmed. Selecting outside it, or
/// pressing Escape within it, cancels it.
///
/// It is fixed to the window, so it mustn't be within an element that contains its layout, such as
/// the tab bar, which is a size container.
#[component]
pub(super) fn Popup(title: String, oncancel: EventHandler, children: Element) -> Element {
    rsx! {
        div {
            class: "popup-backdrop",
            onclick: move |_| oncancel.call(()),
            div {
                class: "popup",
                onclick: |event| event.stop_propagation(),
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        oncancel.call(());
                    }
                },
                h2 { {title} }
                {children}
            }
        }
    }
}

/// Why the last attempt failed, below the popup's fields, if it did.
#[component]
pub(super) fn PopupError(error: Option<String>) -> Element {
    rsx! {
        if let Some(error) = error {
            div { class: "popup-error", {error} }
        }
    }
}

/// Cancel and confirm buttons, at the bottom right of a popup. Confirming submits the popup's form.
#[component]
pub(super) fn PopupButtons(confirm: &'static str, oncancel: EventHandler) -> Element {
    rsx! {
        div { class: "popup-buttons",
            button { r#type: "button", class: "action", onclick: move |_| oncancel.call(()), "Cancel" }
            button { r#type: "submit", class: "action primary", {confirm} }
        }
    }
}
