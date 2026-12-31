//! The menu that right-clicking an item or track opens, or holding it on phones, and the popup for
//! adding tracks to a playlist. Both are shown over the whole window.

use dioxus::{html::geometry::ClientPoint, prelude::*};

use super::{notices::NoticeList, popup::{Popup, PopupError}};
use crate::gui::{
    Remote,
    library::{SharedLibrary, loaded, use_query},
    navigation::{LyricsSong, Navigator, View},
    playlists::{
        DeletePopup,
        EntryChange,
        Image,
        NamePopup,
        NewKind,
        PlaylistChanges,
        PlaylistEditor,
        PlaylistImage,
        SavedFile,
        count,
        kind_label,
        queries::open_in_editor,
    },
    sidebar::{enqueue::Enqueuer, playlist::SidebarPlaylist},
};
use crate::{
    library::Library,
    model::TrackPath,
    player::Command,
    playlist::{Added, Listed, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName, Removal},
    queue::{Enqueue, Entry, EntryId},
    storage,
};

/// What a menu or the popup acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// An item that yields tracks, which are read from the library when they are added.
    Item(Enqueue),
    /// A queue entry, which is queued again as its item, but adds the tracks that it holds, in
    /// their order.
    Entry { item: Enqueue, tracks: Vec<TrackPath> },
    /// Tracks that can only be added, such as the whole queue's.
    Tracks(Vec<TrackPath>),
}

impl Target {
    /// A queue entry, as it is now.
    pub(crate) fn entry(entry: &Entry) -> Self {
        Target::Entry {
            item: entry.item().clone(),
            tracks: entry.tracks().iter().map(|track| track.path().clone()).collect(),
        }
    }

    /// The item that Enqueue and Shuffle queue, if there is one.
    fn item(&self) -> Option<&Enqueue> {
        match self {
            Target::Item(item) | Target::Entry { item, .. } => Some(item),
            Target::Tracks(_) => None,
        }
    }

    /// The playlist or query that this is, if it is one, with its name, which can be deleted.
    fn saved(&self) -> Option<(SavedFile, String)> {
        match self {
            Target::Item(Enqueue::List { file, name } | Enqueue::Set { file, name }) => {
                Some((SavedFile::Playlist(file.clone()), name.to_string()))
            },
            Target::Item(Enqueue::Query(file)) => Some((SavedFile::Query(file.clone()), file.to_string())),
            _ => None,
        }
    }

    /// The tracks to add, read from the library if they aren't held. Tracks that aren't in the
    /// library, such as a playlist's missing entries, are left out.
    pub(crate) fn into_tracks(self, library: &mut Library) -> Result<Vec<TrackPath>, storage::Error> {
        match self {
            Target::Item(item) => {
                let tracks = item.resolve(library)?.tracks;
                Ok(tracks.iter().map(|track| track.path().clone()).collect())
            },
            Target::Entry { tracks, .. } | Target::Tracks(tracks) => Ok(tracks),
        }
    }
}

/// What the menu's Remove entry removes, where the item is shown within something that it can be
/// removed from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::enum_variant_names, reason = "each reads as where it's removed from")]
pub(crate) enum Remove {
    FromQueue(EntryId),
    /// One of an entry's tracks, by its index and path, leaving the rest as the same entry.
    FromEntry(EntryId, usize, TrackPath),
    FromPlaylist(PlaylistFile, Removal),
}

impl Remove {
    /// What removing it is called, in title case.
    pub(crate) fn title(&self) -> &'static str {
        match self {
            Remove::FromQueue(_) | Remove::FromEntry(..) => "Remove from Queue",
            Remove::FromPlaylist(..) => "Remove from Playlist",
        }
    }

    /// Removes it, from the queue or in the background from the playlist.
    pub(crate) fn apply(self, remote: Remote, editor: PlaylistEditor) {
        match self {
            Remove::FromQueue(id) => remote.send(Command::Remove(id)),
            Remove::FromEntry(id, index, path) => remote.send(Command::RemoveTrack(id, index, path)),
            Remove::FromPlaylist(file, removal) => editor.change(file, EntryChange::Remove(removal)),
        }
    }
}

/// An open menu, at the pointer.
#[derive(Debug, Clone, PartialEq)]
struct OpenMenu {
    x: f64,
    y: f64,
    target: Target,
    remove: Option<Remove>,
}

/// Opens the menu, and the popups that it leads to. Cheap to copy.
#[derive(Clone, Copy)]
pub(crate) struct ItemMenu {
    menu: Signal<Option<OpenMenu>>,
    adding: Signal<Option<Target>>,
    /// A playlist or query to confirm deleting, with its name.
    deleting: Signal<Option<(SavedFile, String)>>,
}

impl ItemMenu {
    pub(crate) fn new() -> Self {
        ItemMenu { menu: Signal::new(None), adding: Signal::new(None), deleting: Signal::new(None) }
    }

    /// Opens the menu for `target` where the pointer is, for an `oncontextmenu` event. The event
    /// goes no further, so that a row's menu isn't replaced by the menu of what contains it.
    pub(crate) fn open(self, event: MouseEvent, target: Target) {
        self.open_removable(event, target, None);
    }

    /// Opens the menu, with an entry that removes the item from what shows it.
    pub(crate) fn open_removable(mut self, event: MouseEvent, target: Target, remove: Option<Remove>) {
        event.prevent_default();
        event.stop_propagation();
        let point = event.client_coordinates();
        self.menu.set(Some(OpenMenu { x: point.x, y: point.y, target, remove }));
    }

    /// An `oncontextmenu` handler that opens the menu for an item.
    pub(crate) fn opener(self, item: Enqueue) -> impl FnMut(MouseEvent) + 'static {
        move |event| self.open(event, Target::Item(item.clone()))
    }

    /// An `oncontextmenu` handler that opens the menu for an item, which can be removed from what
    /// shows it.
    pub(crate) fn removable_opener(self, item: Enqueue, remove: Remove) -> impl FnMut(MouseEvent) + 'static {
        move |event| self.open_removable(event, Target::Item(item.clone()), Some(remove.clone()))
    }

    /// Opens the popup for adding tracks to a playlist, such as to save the queue.
    pub(crate) fn add_to_playlist(mut self, target: Target) {
        self.adding.set(Some(target));
    }

    /// Opens the popup that confirms deleting a playlist or query.
    fn delete(mut self, saved: (SavedFile, String)) {
        self.deleting.set(Some(saved));
    }
}

/// Whichever of the menu and its popups is open.
#[component]
pub(crate) fn ItemMenus() -> Element {
    let ItemMenu { mut menu, mut adding, mut deleting } = use_context();

    rsx! {
        if let Some(open) = menu() {
            Menu { open, onclose: move |_| menu.set(None) }
        }
        if let Some(target) = adding() {
            AddPopup { target, onclose: move |_| adding.set(None) }
        }
        if let Some((file, name)) = deleting() {
            DeletePopup { file, name, onclose: move |_| deleting.set(None) }
        }
    }
}

/// How far, in pixels, a held item is dragged before the menu gives way to the drag. Less is only
/// the finger wavering.
const DRAG_DISTANCE: f64 = 16.0;

/// Enqueue, Shuffle, "Add to Playlist", "View Lyrics" for a single song, whether or not it has any,
/// Remove where the item can be removed from what shows it, "Edit in Sidebar" for a playlist, "Open
/// in Editor" for a query, on desktops, and Delete for either. It's at the pointer, or on phones,
/// across the bottom of the screen. Pressing anywhere outside it, Escape, or Android's Back, closes
/// it.
///
/// Holding an item on a phone also starts dragging it, if it can be, so the menu closes if the
/// finger then moves, and the drag carries on.
#[component]
fn Menu(open: OpenMenu, onclose: EventHandler) -> Element {
    let enqueuer = use_context::<Enqueuer>();
    let item_menu = use_context::<ItemMenu>();
    let navigator = use_context::<Navigator>();
    let remote = use_context::<Remote>();
    let editor = PlaylistEditor::use_new();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let library = use_context::<SharedLibrary>();
    let notices = use_context::<NoticeList>();
    #[cfg(not(desktop))]
    let panes = use_context::<crate::gui::window::panes::Panes>();
    #[cfg(not(desktop))]
    crate::gui::window::back::BackStack::use_handler(move |()| onclose.call(()));
    // Where the item was first dragged over the menu.
    let mut dragged_from = use_hook(|| CopyValue::new(None::<ClientPoint>));
    let OpenMenu { x, y, target, remove } = open;
    let enqueue = target.item().cloned();
    let enqueue_label = enqueuer.enqueue_label();
    // Shuffling a single track would do nothing, and a Set open in the sidebar has its own order.
    let shuffle_label = enqueuer.shuffle_label();
    let shuffle = enqueue.as_ref()
        .filter(|item| !item.is_track() && shuffle_label.is_some())
        .map(|item| item.clone().shuffled());
    let song = enqueue.as_ref().and_then(Enqueue::track).cloned();
    let saved = target.saved();
    // A playlist can be opened in the sidebar, and a query in another application, which only
    // desktops have.
    let (playlist, query) = match &saved {
        Some((SavedFile::Playlist(file), _)) => (Some(file.clone()), None),
        Some((SavedFile::Query(file), _)) if cfg!(desktop) => (None, Some(file.clone())),
        _ => (None, None),
    };
    // Kept within the window, as far as the menu's size. Its width is fixed in the styles, and
    // its height is about 31 px for each entry, plus its padding and border.
    let entries = 1 + [
        enqueue.is_some(),
        shuffle.is_some(),
        song.is_some(),
        remove.is_some(),
        playlist.is_some(),
        query.is_some(),
        saved.is_some(),
    ]
        .into_iter()
        .filter(|&shown| shown)
        .count();
    let height = entries * 31 + 10;
    // On phones, the styles alone place it.
    let style = cfg!(desktop).then(|| format!(
        "--menu-height: {height}px; \
         left: min({x}px, calc(100vw - var(--menu-width))); \
         top: min({y}px, calc(100vh - var(--menu-height)));"
    ));

    rsx! {
        div {
            class: "menu-backdrop",
            onmousedown: move |_| onclose.call(()),
            oncontextmenu: move |event| {
                event.prevent_default();
                onclose.call(());
            },
            // The item can't be dropped here, so letting go without moving leaves the menu open.
            ondragover: move |event: DragEvent| {
                let point = event.client_coordinates();
                let from = *dragged_from.write().get_or_insert(point);
                if (point - from).length() > DRAG_DISTANCE {
                    onclose.call(());
                }
            },
            div {
                class: "menu",
                style,
                // Focused when it opens, so that Escape reaches it.
                tabindex: "-1",
                onmounted: |event| async move {
                    _ = event.set_focus(true).await;
                },
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        onclose.call(());
                    }
                },
                onmousedown: |event| event.stop_propagation(),
                if let Some(item) = enqueue {
                    button {
                        onclick: move |_| {
                            enqueuer.push(item.clone());
                            onclose.call(());
                        },
                        {enqueue_label}
                    }
                }
                if let Some(item) = shuffle {
                    button {
                        onclick: move |_| {
                            enqueuer.push(item.clone());
                            onclose.call(());
                        },
                        {shuffle_label}
                    }
                }
                button {
                    onclick: {
                        let target = target.clone();
                        move |_| {
                            item_menu.add_to_playlist(target.clone());
                            onclose.call(());
                        }
                    },
                    "Add to Playlist"
                }
                if let Some(song) = song {
                    button {
                        onclick: move |_| {
                            navigator.open(View::Lyrics(LyricsSong::Song(song.clone())));
                            // The song may be in the queue, on the other pane.
                            #[cfg(not(desktop))]
                            panes.show_content();
                            onclose.call(());
                        },
                        "View Lyrics"
                    }
                }
                if let Some(remove) = remove {
                    button {
                        onclick: {
                            let remove = remove.clone();
                            move |_| {
                                remove.clone().apply(remote, editor);
                                onclose.call(());
                            }
                        },
                        {remove.title()}
                    }
                }
                if let Some(file) = playlist {
                    button {
                        onclick: move |_| {
                            sidebar_playlist.open(file.clone());
                            onclose.call(());
                        },
                        "Edit in Sidebar"
                    }
                }
                if let Some(file) = query {
                    button {
                        onclick: move |_| {
                            open_in_editor(library.clone(), notices, file.clone());
                            onclose.call(());
                        },
                        "Open in Editor"
                    }
                }
                if let Some(saved) = saved {
                    button {
                        onclick: move |_| {
                            item_menu.delete(saved.clone());
                            onclose.call(());
                        },
                        "Delete"
                    }
                }
            }
        }
    }
}

/// Every playlist, to add the tracks to, or a new one. A notice says what was added.
#[component]
fn AddPopup(target: Target, onclose: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let mut notices = use_context::<NoticeList>();
    let changes = use_context::<PlaylistChanges>();
    let mut creating = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let playlists = use_query(|| |library: &mut Library| -> std::io::Result<_> {
        let data_dir = library.data_dir();
        let listed = PlaylistFile::all(data_dir)?.into_iter()
            .map(|listed| (Image::read(&SavedFile::Playlist(listed.file.clone()), data_dir), listed))
            .collect::<Vec<_>>();
        Ok(listed)
    });

    // Adds the tracks to a playlist, which may be created first.
    let add = {
        let (library, target) = (library.clone(), target.clone());
        move |destination: Destination| {
            let (library, target) = (library.clone(), target.clone());
            spawn(async move {
                let added = library.query(move |library| -> Result<_, PlaylistError> {
                    let file = destination.into_file(library)?;
                    let tracks = target.into_tracks(library)?;
                    if tracks.is_empty() {
                        return Ok(None);
                    }
                    let given = tracks.len();
                    Ok(Some((file.add(tracks, library)?, given)))
                }).await;
                match added {
                    Ok(added) => {
                        onclose.call(());
                        changes.changed();
                        notices.info(added_text(added));
                    },
                    Err(failed) => error.set(Some(failed.to_string())),
                }
            });
        }
    };

    if creating() {
        let add = add.clone();
        return rsx! {
            NamePopup {
                title: "New Playlist".to_owned(),
                confirm: "Create",
                initial: String::new(),
                kinds: &NewKind::PLAYLISTS,
                error,
                oncancel: onclose,
                onsubmit: move |(name, kind): (PlaylistName, NewKind)| {
                    // Only playlists are offered.
                    if let NewKind::Playlist(kind) = kind {
                        add(Destination::New(name, kind));
                    }
                },
            }
        };
    }

    rsx! {
        Popup { title: "Add to Playlist", oncancel: onclose,
            div { class: "popup-list",
                {loaded(&playlists.read(), |playlists: &Vec<(Option<Image>, Listed)>| rsx! {
                    for (image, Listed { file, name, kind }) in playlists {
                        button {
                            key: "{file}",
                            class: "popup-row",
                            onclick: {
                                let (file, add) = (file.clone(), add.clone());
                                move |_| add(Destination::Existing(file.clone()))
                            },
                            PlaylistImage { image: image.clone(), class: "popup-image" }
                            span { class: "popup-row-name", "{name}" }
                            span { class: "detail", {kind_label(*kind)} }
                        }
                    }
                })}
            }
            PopupError { error: error() }
            div { class: "popup-buttons",
                button { class: "action", onclick: move |_| creating.set(true), "New Playlist" }
                button { class: "action", onclick: move |_| onclose.call(()), "Cancel" }
            }
        }
    }
}

/// The playlist that tracks are added to.
enum Destination {
    Existing(PlaylistFile),
    /// A playlist to create first.
    New(PlaylistName, PlaylistKind),
}

impl Destination {
    fn into_file(self, library: &mut Library) -> Result<PlaylistFile, PlaylistError> {
        match self {
            Destination::Existing(file) => Ok(file),
            Destination::New(name, kind) => kind.create(name, library),
        }
    }
}

/// Says what adding tracks did, given how many there were. `None` if there weren't any.
pub(crate) fn added_text(added: Option<(Added, usize)>) -> String {
    match added {
        None => "nothing was added, because there are no tracks".to_owned(),
        Some((Added { name, count: 0 }, _)) => format!("{name} already has every one of those tracks"),
        Some((Added { name, count: added }, given)) if added == given => {
            format!("added {} to {name}", count(added, "track"))
        },
        Some((Added { name, count: added }, given)) => format!(
            "added {} to {name}, which already had the other {}",
            count(added, "track"),
            given - added,
        ),
    }
}
