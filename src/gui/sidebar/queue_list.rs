//! The queue, in the sidebar: each item beside the tracks that it yielded.

use dioxus::prelude::*;

use super::{enqueue::Enqueuer, playlist::{Opened, SidebarPlaylist}};
use crate::gui::{
    Live,
    Remote,
    components::{
        icons::{Icon, IconAction, ThemeIcon},
        item_menu::{ItemMenu, Remove, Target},
        notices::NoticeList,
    },
    format_time,
    library::{DropTarget, LibraryDrag, SharedSettings},
    playlists::{EntryChange, PlaylistEditor, kind_label},
    window::layout::QueueMode,
};
use crate::{
    player::Command,
    playlist::{PlaylistKind, Removal},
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
    /// The index of the entry that it is over, which it would take the place of. Over the queue's
    /// header, it's the first.
    over: Option<usize>,
}

impl Drag {
    /// Moves the entry to take the place of `to`, at `index`, in the queue or the List open in its
    /// place.
    fn drop_on(self, to: EntryId, index: usize, opened: Option<&Opened>, editor: PlaylistEditor, remote: Remote) {
        if self.from == index {
            return;
        }
        match opened {
            // A List's entries each stand for one of its tracks.
            Some(opened) => {
                if let (Some(from), Some(to)) = (opened.entry(self.id, 0), opened.entry(to, 0)) {
                    let change = EntryChange::Move { from: from.clone(), to: to.clone() };
                    editor.change(opened.file.clone(), change);
                }
            },
            None => remote.send(Command::Move(self.id, index)),
        }
    }
}

/// `mode` is how much of the sidebar the user chose for the queue. A short window overrides it, and
/// hides the toggle.
#[component]
pub(crate) fn QueueList(mode: Signal<QueueMode>) -> Element {
    let remote = use_context::<Remote>();
    let item_menu = use_context::<ItemMenu>();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let enqueuer = use_context::<Enqueuer>();
    let library_drag = use_context::<LibraryDrag>();
    let Live { state: live, .. } = use_context();
    let editor = PlaylistEditor::use_new();
    let mut drag = use_signal(|| None::<Drag>);

    let state = live.read();
    let current = state.queue.current_index();
    let entries = state.queue.entries();
    // A playlist that is open in place of the queue.
    let opened = sidebar_playlist.opened();
    // An item from the content area dropped here goes at the start, and the queue handles the drop
    // itself. An entry dropped here goes first, as though dropped on the first entry, which shows
    // where it would go.
    let first = entries.first().map(|entry| entry.id());
    let header = rsx! {
        div {
            class: "queue-header",
            class: if library_drag.target() == Some(DropTarget::Start) { "drop-start" },
            ondragover: move |event| {
                event.stop_propagation();
                if library_drag.over(DropTarget::Start) {
                    event.prevent_default();
                }
                if let Some(current) = drag() {
                    event.prevent_default();
                    if current.over != Some(0) {
                        drag.set(Some(Drag { over: Some(0), ..current }));
                    }
                }
            },
            ondrop: {
                let opened = opened.clone();
                move |event: DragEvent| {
                    let Some(dragged) = drag() else { return };
                    event.prevent_default();
                    event.stop_propagation();
                    drag.set(None);
                    if let Some(first) = first {
                        dragged.drop_on(first, 0, opened.as_ref(), editor, remote);
                    }
                }
            },
            match &opened {
                Some(opened) => rsx! {
                    span { class: "queue-title", "{opened.name} ({kind_label(opened.kind)})" }
                },
                None => rsx! { span { class: "queue-title", "Queue" } },
            }
            div { class: "queue-actions",
                if opened.is_some() {
                    IconAction {
                        icon: Icon::Close,
                        name: "Close",
                        description: "bring the queue back",
                        class: "queue-action",
                        onclick: move |_| sidebar_playlist.close(),
                    }
                } else if !entries.is_empty() {
                    IconAction {
                        icon: Icon::AddToPlaylist,
                        name: "Add to Playlist",
                        description: "add every track, including played ones, to a playlist",
                        class: "queue-action",
                        onclick: move |_| {
                            // Read when selected, as the queue can change in between.
                            let tracks = live.read().queue.entries().iter()
                                .flat_map(|entry| entry.tracks())
                                .map(|track| track.path().clone())
                                .collect();
                            item_menu.add_to_playlist(Target::Tracks(tracks));
                        },
                    }
                    IconAction {
                        icon: Icon::Clear,
                        name: "Clear",
                        description: "remove every entry",
                        class: "queue-action",
                        onclick: move |_| remote.send(Command::Clear),
                    }
                }
                QueueToggle { mode }
            }
        }
    };
    let status = match &opened {
        _ if !entries.is_empty() => rsx! {},
        Some(opened) => rsx! { div { class: "status", "This {kind_label(opened.kind)} is empty." } },
        None => rsx! { div { class: "status", "Nothing is queued." } },
    };
    // On desktops, the status is last, as an item dragged to the end is shown below the last child.
    #[cfg(desktop)]
    let end = status;
    // On phones, swiping the header or the space after the entries, which stretches to the bottom,
    // steps the queue's mode, as its toggle is hidden.
    #[cfg(not(desktop))]
    let (header, end) = (
        rsx! { crate::gui::window::panes::QueueSwipe { mode, {header} } },
        rsx! {
            crate::gui::window::panes::QueueSwipe { mode,
                div { class: "queue-end", {status} }
            }
        },
    );

    rsx! {
        // An item from the content area dropped anywhere but on an entry or the header goes at the
        // end. Entries and the header stop the events that they handle themselves.
        section {
            class: "queue",
            class: if library_drag.target() == Some(DropTarget::End) { "drop-end" },
            ondragover: move |event| {
                event.stop_propagation();
                if library_drag.over(DropTarget::End) {
                    // Allows the drop.
                    event.prevent_default();
                }
            },
            ondrop: move |event| {
                event.prevent_default();
                if let Some((item, target)) = library_drag.dropped() {
                    enqueuer.insert(item, target.next(&live.peek().queue));
                }
            },
            {header}
            for (index, entry) in entries.iter().enumerate() {
                QueueEntry {
                    key: "{entry.id().number()}",
                    index,
                    progress: Progress::of(index, current),
                    drag,
                }
            }
            {end}
        }
    }
}

/// Expands the queue upward, reducing the now-playing panel to a single row, or collapses it again.
#[component]
fn QueueToggle(mode: Signal<QueueMode>) -> Element {
    let settings = use_context::<SharedSettings>();
    let notices = use_context::<NoticeList>();
    let expanded = mode().expanded();

    rsx! {
        button {
            class: "toggle",
            title: if expanded { "Collapse Queue" } else { "Expand Queue" },
            onclick: move |_| mode().toggled().choose(mode, &settings, notices),
            ThemeIcon { icon: if expanded { Icon::Down } else { Icon::Up } }
        }
    }
}

/// An item, beside its tracks. It can be dragged onto another entry to take its place.
///
/// While a playlist is open in place of the queue, the entry stands for some of its entries: a
/// List's track, or a Set's album. Removing or moving it changes the playlist, and a Set's entries
/// can't be moved.
#[component]
fn QueueEntry(index: usize, progress: Progress, drag: Signal<Option<Drag>>) -> Element {
    let remote = use_context::<Remote>();
    let enqueuer = use_context::<Enqueuer>();
    let library_drag = use_context::<LibraryDrag>();
    let item_menu = use_context::<ItemMenu>();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let editor = PlaylistEditor::use_new();
    let Live { state: live, .. } = use_context();
    let state = live.read();
    // The entry is read here rather than passed in, because comparing entries would be slow.
    let Some(entry) = state.queue.entries().get(index) else { return rsx! {} };
    let id = entry.id();
    let first = &entry.tracks()[0];
    let Description { title, detail, shuffled } = Description::of(entry.item(), first);
    // A track queued on its own takes both columns, and is selected through its item.
    let single = entry.item().is_track();
    let opened = sidebar_playlist.opened();
    let draggable = opened.as_ref().is_none_or(|opened| opened.kind == PlaylistKind::List);
    // Where the entry is removed from.
    let remove = match &opened {
        Some(opened) => opened.removal(entry)
            .map(|removal| Remove::FromPlaylist(opened.file.clone(), removal)),
        None => Some(Remove::FromQueue(id)),
    };
    let drop_class = match drag() {
        Some(Drag { from, over: Some(over), .. }) if over == index && from < index => "drop-after",
        Some(Drag { from, over: Some(over), .. }) if over == index && from > index => "drop-before",
        // An item from the content area goes after the entry.
        _ if library_drag.target() == Some(DropTarget::After(id)) => "drop-after",
        _ => "",
    };

    rsx! {
        // The whole entry accepts drops, but only its item can be dragged. An entry being dragged
        // takes its place, and an item from the content area goes after it.
        div {
            class: "entry {progress.class()} {drop_class}",
            ondragover: move |event| {
                // Allows the drop, and stops the queue treating it as being at the end.
                event.prevent_default();
                event.stop_propagation();
                library_drag.over(DropTarget::After(id));
                if let Some(current) = drag() && current.over != Some(index) {
                    drag.set(Some(Drag { over: Some(index), ..current }));
                }
            },
            ondrop: {
                let opened = opened.clone();
                move |event: DragEvent| {
                    event.prevent_default();
                    event.stop_propagation();
                    if let Some((item, target)) = library_drag.dropped() {
                        enqueuer.insert(item, target.next(&live.peek().queue));
                        return;
                    }
                    if let Some(dragged) = drag.take() {
                        dragged.drop_on(id, index, opened.as_ref(), editor, remote);
                    }
                }
            },
            div {
                class: "entry-item",
                class: if single { "single" },
                class: if !draggable { "fixed" },
                draggable: if draggable { "true" } else { "false" },
                ondragstart: move |event| {
                    if draggable {
                        drag.set(Some(Drag { id, from: index, over: None }));
                    } else {
                        event.prevent_default();
                    }
                },
                ondragend: move |_| drag.set(None),
                onclick: move |_| {
                    if single {
                        remote.send(Command::Select(id, 0));
                    }
                },
                oncontextmenu: {
                    let remove = remove.clone();
                    move |event| {
                        // Read when opened, as the queue can change in between.
                        let state = live.read();
                        if let Some(entry) = state.queue.entries().iter().find(|entry| entry.id() == id) {
                            item_menu.open_removable(event, Target::entry(entry), remove.clone());
                        }
                    }
                },
                div { class: "entry-text",
                    div { class: "entry-title",
                        title: if shuffled { format!("Shuffled: {title}") } else { title.clone() },
                        if shuffled {
                            ThemeIcon { icon: Icon::Shuffle }
                            " "
                        }
                        {title.as_str()}
                    }
                    div { class: "entry-detail", {detail} }
                }
                if single {
                    span { class: "time", {format_time(*first.duration())} }
                }
                div { class: "entry-actions",
                    // A playlist's entries are already as small as they can be.
                    if entry.tracks().len() > 1 && opened.is_none() {
                        button {
                            title: "Decompose: replace with an entry for each track",
                            onclick: move |_| remote.send(Command::Decompose(id)),
                            ThemeIcon { icon: Icon::Decompose }
                        }
                    }
                    if let Some(remove) = remove.clone() {
                        button {
                            title: remove.title(),
                            onclick: move |event| {
                                // Otherwise, a single track would also be selected.
                                event.stop_propagation();
                                remove.clone().apply(remote, editor);
                            },
                            ThemeIcon { icon: Icon::Close }
                        }
                    }
                }
            }
            if !single {
                ol { class: "entry-tracks",
                    for (track_index, track) in entry.tracks().iter().enumerate() {
                        li { key: "{track_index}",
                            {
                                // A track is removed from the entry alone, or from an open Set.
                                let remove = match &opened {
                                    Some(opened) => opened.entry(id, track_index).map(|entry| {
                                        Remove::FromPlaylist(opened.file.clone(), Removal::Entry(entry.clone()))
                                    }),
                                    None => Some(Remove::FromEntry(id, track_index, track.path().clone())),
                                };
                                rsx! {
                                    // Not a button, so that it can hold the button that removes it.
                                    div {
                                        class: "queue-track {track_progress(progress, track_index, entry.cursor()).class()}",
                                        title: "{track.artist_text()} - {track.title()}",
                                        onclick: move |_| remote.send(Command::Select(id, track_index)),
                                        oncontextmenu: {
                                            let (item, remove) = (Enqueue::Track(track.path().clone()), remove.clone());
                                            move |event| item_menu.open_removable(event, Target::Item(item.clone()), remove.clone())
                                        },
                                        span { class: "queue-track-title", "{track.title()}" }
                                        span { class: "time", {format_time(*track.duration())} }
                                        if let Some(remove) = remove.clone() {
                                            button {
                                                class: "remove",
                                                title: remove.title(),
                                                onclick: move |event| {
                                                    // Otherwise, the track would also be selected.
                                                    event.stop_propagation();
                                                    remove.clone().apply(remote, editor);
                                                },
                                                ThemeIcon { icon: Icon::Close }
                                            }
                                        }
                                    }
                                }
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

/// How an entry is described in the queue.
struct Description {
    title: String,
    detail: String,
    shuffled: bool,
}

impl Description {
    /// Describes an item, from its first track.
    fn of(item: &Enqueue, first: &Play) -> Self {
        let plain = |title: String, detail: String| Description { title, detail, shuffled: false };
        match item {
            Enqueue::Track(_) => plain(first.title().to_string(), first.artist_text().to_string()),
            Enqueue::Album(_) => plain(first.album().title().to_string(), first.artist().name().to_string()),
            Enqueue::Tracklist(path) => {
                let name = path.as_path().file_stem().unwrap_or_default().to_string_lossy();
                plain(format!("{} ({name})", first.album().title()), first.artist().name().to_string())
            },
            Enqueue::Artist(_) => plain(first.artist().name().to_string(), "Every album".to_owned()),
            Enqueue::List { name, .. } => plain(name.to_string(), "List".to_owned()),
            Enqueue::Set { name, .. } => plain(name.to_string(), "Set".to_owned()),
            Enqueue::Query(file) => plain(file.to_string(), "Query".to_owned()),
            Enqueue::Modified(Modifier::Shuffled, inner) => {
                Description { shuffled: true, ..Self::of(inner, first) }
            },
        }
    }
}
