//! The queue, in the sidebar: each item beside the tracks that it yielded.

use dioxus::prelude::*;

use super::{Live, Remote, format_time, item_menu::{ItemMenu, Remove, Target}, layout::SavedLayout, library::SharedLibrary, notices::NoticeList};
use crate::{
    player::Command,
    queue::{Enqueue, EntryId, Modifier, Play},
};

/// Where an entry or track is, relative to the current track.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Played,
    Current,
    Upcoming,
}

impl Progress {
    /// Compares two positions, where the first is being described.
    fn of(index: usize, current: Option<usize>) -> Self {
        match current {
            // At the end of the queue, everything has played.
            None => Progress::Played,
            Some(current) if index < current => Progress::Played,
            Some(current) if index == current => Progress::Current,
            Some(_) => Progress::Upcoming,
        }
    }

    fn class(self) -> &'static str {
        match self {
            Progress::Played => "played",
            Progress::Current => "current",
            Progress::Upcoming => "",
        }
    }
}

/// An entry being dragged to a new place.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Drag {
    id: EntryId,
    from: usize,
    /// The index of the entry that it is over, which it would take the place of.
    over: Option<usize>,
}

/// `expanded` is whether the user chose to expand the queue, taking space from the now-playing
/// panel. A short window overrides it, and hides the toggle.
#[component]
pub(super) fn QueueList(expanded: Signal<bool>) -> Element {
    let remote = use_context::<Remote>();
    let item_menu = use_context::<ItemMenu>();
    let Live { state: live, .. } = use_context();
    let drag = use_signal(|| None::<Drag>);

    let state = live.read();
    let current = state.queue.current_index();
    let entries = state.queue.entries();

    rsx! {
        section { class: "queue",
            div { class: "queue-header",
                span { "Queue" }
                div { class: "queue-actions",
                    if !entries.is_empty() {
                        button {
                            class: "save",
                            title: "Save every track, including played ones, to a playlist",
                            onclick: move |_| {
                                // Read when selected, as the queue can change in between.
                                let tracks = live.read().queue.entries().iter()
                                    .flat_map(|entry| entry.tracks())
                                    .map(|track| track.path().clone())
                                    .collect();
                                item_menu.add_to_playlist(Target::Tracks(tracks));
                            },
                            "Save"
                        }
                        button {
                            class: "clear",
                            title: "Remove every entry",
                            onclick: move |_| remote.send(Command::Clear),
                            "Clear"
                        }
                    }
                    QueueToggle { expanded }
                }
            }
            if entries.is_empty() {
                div { class: "status", "Nothing is queued." }
            }
            for (index, entry) in entries.iter().enumerate() {
                QueueEntry {
                    key: "{entry.id().number()}",
                    index,
                    progress: Progress::of(index, current),
                    drag,
                }
            }
        }
    }
}

/// Expands the queue upward, reducing the now-playing panel to a single row, or collapses it again.
#[component]
fn QueueToggle(expanded: Signal<bool>) -> Element {
    let library = use_context::<SharedLibrary>();
    let notices = use_context::<NoticeList>();

    rsx! {
        button {
            class: "toggle",
            title: if expanded() { "Collapse queue" } else { "Expand queue" },
            onclick: move |_| {
                expanded.toggle();
                SavedLayout::save_queue_expanded(library.clone(), notices, expanded());
            },
            if expanded() { "▾" } else { "▴" }
        }
    }
}

/// An item, beside its tracks. It can be dragged onto another entry to take its place.
#[component]
fn QueueEntry(index: usize, progress: Progress, drag: Signal<Option<Drag>>) -> Element {
    let remote = use_context::<Remote>();
    let item_menu = use_context::<ItemMenu>();
    let Live { state: live, .. } = use_context();
    let state = live.read();
    // The entry is read here rather than passed in, because comparing entries would be slow.
    let Some(entry) = state.queue.entries().get(index) else { return rsx! {} };
    let id = entry.id();
    let first = &entry.tracks()[0];
    let (title, detail) = describe(entry.item(), first);
    // A track queued on its own takes both columns, and is selected through its item.
    let single = entry.item().is_track();
    let drop_class = match drag() {
        Some(Drag { from, over: Some(over), .. }) if over == index && from < index => "drop-after",
        Some(Drag { from, over: Some(over), .. }) if over == index && from > index => "drop-before",
        _ => "",
    };

    rsx! {
        // The whole entry accepts drops, but only its item can be dragged.
        div {
            class: "entry {progress.class()} {drop_class}",
            ondragover: move |event| {
                // Allows the drop.
                event.prevent_default();
                if let Some(current) = drag() && current.over != Some(index) {
                    drag.set(Some(Drag { over: Some(index), ..current }));
                }
            },
            ondrop: move |event| {
                event.prevent_default();
                if let Some(Drag { id, from, .. }) = drag.take() && from != index {
                    remote.send(Command::Move(id, index));
                }
            },
            div {
                class: if single { "entry-item single" } else { "entry-item" },
                draggable: "true",
                ondragstart: move |_| drag.set(Some(Drag { id, from: index, over: None })),
                ondragend: move |_| drag.set(None),
                onclick: move |_| {
                    if single {
                        remote.send(Command::Select(id, 0));
                    }
                },
                oncontextmenu: move |event| {
                    // Read when opened, as the queue can change in between.
                    let state = live.read();
                    if let Some(entry) = state.queue.entries().iter().find(|entry| entry.id() == id) {
                        item_menu.open_removable(event, Target::entry(entry), Some(Remove::FromQueue(id)));
                    }
                },
                div { class: "entry-text",
                    div { class: "entry-title", title: title.as_str(), {title.as_str()} }
                    div { class: "entry-detail", {detail} }
                }
                if single {
                    span { class: "time", {format_time(*first.duration())} }
                }
                div { class: "entry-actions",
                    if entry.tracks().len() > 1 {
                        button {
                            title: "Replace with an entry for each track",
                            onclick: move |_| remote.send(Command::Decompose(id)),
                            "⇉"
                        }
                    }
                    button {
                        title: "Remove from the queue",
                        onclick: move |event| {
                            // Otherwise, a single track would also be selected.
                            event.stop_propagation();
                            remote.send(Command::Remove(id));
                        },
                        "×"
                    }
                }
            }
            if !single {
                ol { class: "entry-tracks",
                    for (track_index, track) in entry.tracks().iter().enumerate() {
                        li { key: "{track_index}",
                            button {
                                class: "queue-track {track_progress(progress, track_index, entry.cursor()).class()}",
                                title: "{track.artist_text()} - {track.title()}",
                                onclick: move |_| remote.send(Command::Select(id, track_index)),
                                oncontextmenu: item_menu.opener(Enqueue::Track(track.path().clone())),
                                span { class: "queue-track-title", "{track.title()}" }
                                span { class: "time", {format_time(*track.duration())} }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Only the current entry's cursor is meaningful. Every track of another entry has the same
/// progress as the entry.
fn track_progress(entry: Progress, index: usize, cursor: usize) -> Progress {
    match entry {
        Progress::Current => Progress::of(index, Some(cursor)),
        other => other,
    }
}

/// A title and detail for an item, from its first track.
fn describe(item: &Enqueue, first: &Play) -> (String, String) {
    match item {
        Enqueue::Track(_) => (first.title().to_string(), first.artist_text().to_string()),
        Enqueue::Album(_) => (first.album().title().to_string(), first.artist().name().to_string()),
        Enqueue::Tracklist(path) => {
            let name = path.as_path().file_stem().unwrap_or_default().to_string_lossy();
            (format!("{} ({name})", first.album().title()), first.artist().name().to_string())
        },
        Enqueue::Artist(_) => (first.artist().name().to_string(), "Every album".to_owned()),
        Enqueue::List { name, .. } => (name.to_string(), "List".to_owned()),
        Enqueue::Set { name, .. } => (name.to_string(), "Set".to_owned()),
        Enqueue::Modified(Modifier::Shuffled, inner) => {
            let (title, detail) = describe(inner, first);
            (format!("🔀 {title}"), detail)
        },
    }
}
