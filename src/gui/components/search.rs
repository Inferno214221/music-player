//! Searching the Artists, Albums and Playlists grids by title, from a field beside the tabs.

use dioxus::prelude::*;

#[cfg(not(desktop))]
use super::icons::{Icon, ThemeIcon};
use crate::gui::navigation::Navigator;

/// Text that a grid's titles are searched for, ignoring case. Empty, it matches every title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Search {
    /// As it was typed, to show in the field.
    text: String,
    /// Lowercase, to compare with titles.
    lowercase: String,
    /// Whether the field is shown. On phones, it's hidden until a button opens it, as it takes a
    /// row of its own. Closed, nothing is searched for.
    #[cfg(not(desktop))]
    open: bool,
}

impl Search {
    #[cfg(test)]
    fn new(text: String) -> Self {
        let mut search = Search::default();
        search.set_text(text);
        search
    }

    pub(crate) fn set_text(&mut self, text: String) {
        self.lowercase = text.trim().to_lowercase();
        self.text = text;
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Whether anything is being searched for, ignoring spaces at either end.
    pub(crate) fn is_active(&self) -> bool {
        !self.lowercase.is_empty()
    }

    /// Whether a title contains the text, ignoring case.
    pub(crate) fn matches(&self, title: &str) -> bool {
        !self.is_active() || title.to_lowercase().contains(&self.lowercase)
    }

    /// Shown when a grid has nothing that matches, of `things`, such as "albums".
    pub(crate) fn empty(&self, things: &str) -> String {
        format!("No {things} match \u{201c}{}\u{201d}.", self.text.trim())
    }

    #[cfg(not(desktop))]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Shows the field, empty, or hides it, searching for nothing again.
    #[cfg(not(desktop))]
    pub(crate) fn toggled(&self) -> Self {
        Search { open: !self.open, ..Search::default() }
    }
}

/// Searches the open tab's grid. On desktops, it's always shown. On phones, a button shows and
/// hides it. Navigating clears it, and hides it again.
#[component]
pub(crate) fn SearchControls() -> Element {
    #[cfg(desktop)]
    return rsx! { SearchField {} };

    #[cfg(not(desktop))]
    {
        let navigator = use_context::<Navigator>();
        let open = navigator.search().read().is_open();
        rsx! {
            if open {
                SearchField {}
            }
            button {
                class: if open { "search-toggle open" } else { "search-toggle" },
                title: if open { "Hide the search" } else { "Search" },
                onclick: move |_| navigator.toggle_search(),
                ThemeIcon { icon: Icon::Search }
            }
        }
    }
}

/// The field itself. On phones, it's only made once opened, so it takes focus, to type at once.
#[component]
fn SearchField() -> Element {
    let navigator = use_context::<Navigator>();
    #[cfg(desktop)]
    let onmounted = |_: MountedEvent| {};
    #[cfg(not(desktop))]
    let onmounted = |event: MountedEvent| {
        spawn(async move {
            _ = event.data().set_focus(true).await;
        });
    };
    rsx! {
        input {
            class: "search",
            r#type: "search",
            placeholder: "Search",
            title: "Show only those whose titles contain this",
            value: "{navigator.search().read().text()}",
            oninput: move |event| navigator.set_search(event.value()),
            onmounted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Search;

    #[test]
    fn matches_titles_containing_the_text_ignoring_case() {
        let search = Search::new(" first T ".to_owned());
        assert!(search.matches("The First Title + More"));
        assert!(search.matches("FIRST TITLE"));
        assert!(!search.matches("Title First"));
        assert!(Search::new("fé au".to_owned()).matches("CAFÉ AU LAIT"));
    }

    #[test]
    fn empty_text_matches_everything() {
        for text in ["", "  "] {
            let search = Search::new(text.to_owned());
            assert!(!search.is_active());
            assert!(search.matches("Anything"));
        }
    }

    #[cfg(not(desktop))]
    #[test]
    fn closing_clears_the_text() {
        let opened = Search::default().toggled();
        let mut typed = opened.clone();
        typed.set_text("Some".to_owned());
        assert!(typed.is_open() && typed.is_active());
        let closed = typed.toggled();
        assert!(!closed.is_open() && !closed.is_active());
    }
}
