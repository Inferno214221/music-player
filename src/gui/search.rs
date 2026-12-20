//! Searching the Artists, Albums and Playlists grids by title, from a field beside the tabs.

use dioxus::prelude::*;

use super::navigation::Navigator;

/// Text that a grid's titles are searched for, ignoring case. Empty, it matches every title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Search {
    /// As it was typed, to show in the field.
    text: String,
    /// Lowercase, to compare with titles.
    lowercase: String,
}

impl Search {
    pub(super) fn new(text: String) -> Self {
        let lowercase = text.trim().to_lowercase();
        Search { text, lowercase }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Whether anything is being searched for, ignoring spaces at either end.
    pub(super) fn is_active(&self) -> bool {
        !self.lowercase.is_empty()
    }

    /// Whether a title contains the text, ignoring case.
    pub(super) fn matches(&self, title: &str) -> bool {
        !self.is_active() || title.to_lowercase().contains(&self.lowercase)
    }

    /// Shown when a grid has nothing that matches, of `things`, such as "albums".
    pub(super) fn empty(&self, things: &str) -> String {
        format!("No {things} match \u{201c}{}\u{201d}.", self.text.trim())
    }
}

/// Searches the open tab's grid. Navigating clears it.
#[component]
pub(super) fn SearchField() -> Element {
    let navigator = use_context::<Navigator>();
    rsx! {
        input {
            class: "search",
            r#type: "search",
            placeholder: "Search",
            title: "Show only those whose titles contain this",
            value: "{navigator.search().read().text()}",
            oninput: move |event| navigator.set_search(event.value()),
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
}
