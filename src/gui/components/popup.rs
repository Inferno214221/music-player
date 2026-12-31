//! Popups over the window, which ask for something before it is done.

use dioxus::prelude::*;

use super::notices::sentence_case;

/// A popup with a title, over the rest of the window, which is dimmed. Selecting outside it,
/// pressing Escape within it, or Android's Back, cancels it.
///
/// It is fixed to the window, so it mustn't be within an element that contains its layout, such as
/// the tab bar, which is a size container.
///
/// It takes focus when it opens, so that Escape reaches it, unless `focused_field` says that one of
/// its fields takes focus instead.
#[component]
pub(crate) fn Popup(
    title: String,
    oncancel: EventHandler,
    #[props(default)] focused_field: bool,
    children: Element,
) -> Element {
    // Whether the last press started outside the popup. A press that starts inside, such as to
    // select text, and is released outside is also a click outside, which mustn't cancel it.
    let mut pressed_outside = use_signal(|| false);
    // On Android, Back cancels it, before anything else.
    #[cfg(not(desktop))]
    crate::gui::window::back::BackStack::use_handler(move |()| oncancel.call(()));

    rsx! {
        div {
            class: "popup-backdrop",
            onmousedown: move |_| pressed_outside.set(true),
            onclick: move |_| {
                if pressed_outside() {
                    oncancel.call(());
                }
            },
            div {
                class: "popup",
                tabindex: "-1",
                onmounted: move |event| async move {
                    if !focused_field {
                        _ = event.set_focus(true).await;
                    }
                },
                onmousedown: move |event| {
                    event.stop_propagation();
                    pressed_outside.set(false);
                },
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
pub(crate) fn PopupError(error: Option<String>) -> Element {
    rsx! {
        if let Some(error) = error {
            div { class: "popup-error", {sentence_case(&error)} }
        }
    }
}

/// Cancel and confirm buttons, at the bottom right of a popup. Confirming submits the popup's form.
#[component]
pub(crate) fn PopupButtons(confirm: &'static str, oncancel: EventHandler) -> Element {
    rsx! {
        div { class: "popup-buttons",
            button { r#type: "button", class: "action", onclick: move |_| oncancel.call(()), "Cancel" }
            button { r#type: "submit", class: "action primary", {confirm} }
        }
    }
}
