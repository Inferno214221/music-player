//! The Playlists tab, with Lists, Sets and queries together, and a page for each playlist.

use std::{fs, io, path::{Path, PathBuf}, sync::Arc, time::UNIX_EPOCH};

use dioxus::{core::spawn_forever, prelude::*};

use super::{
    TrackSummary,
    artwork::{ArtworkImage, Source},
    enqueue::Enqueuer,
    format_time,
    item_menu::{ItemMenu, Remove},
    library::{SharedLibrary, loaded, use_query},
    library_drag::LibraryDrag,
    navigation::{Navigator, View},
    notices::NoticeList,
    pages::{BackButton, EnqueueButtons, several_discs, track_number},
    popup::{Popup, PopupButtons, PopupError},
    sidebar_playlist::SidebarPlaylist,
};
use crate::{
    library::Library,
    playlist::{EntryRef, Listed, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName, Removal, UnknownType},
    query::QueryFile,
    queue::{Enqueue, Play},
    storage,
};

/// Which kinds of playlist, or queries, the tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PlaylistFilter {
    #[default]
    All,
    Lists,
    Sets,
    Queries,
}

impl PlaylistFilter {
    /// Every filter, in the order shown.
    const ALL: [PlaylistFilter; 4] =
        [PlaylistFilter::All, PlaylistFilter::Lists, PlaylistFilter::Sets, PlaylistFilter::Queries];

    fn label(self) -> &'static str {
        match self {
            PlaylistFilter::All => "All",
            PlaylistFilter::Lists => "Lists",
            PlaylistFilter::Sets => "Sets",
            PlaylistFilter::Queries => "Queries",
        }
    }

    fn shows(self, tile: &Tile) -> bool {
        match (self, tile) {
            (PlaylistFilter::All, _) => true,
            (PlaylistFilter::Lists, Tile::Playlist(_, listed)) => listed.kind == PlaylistKind::List,
            (PlaylistFilter::Sets, Tile::Playlist(_, listed)) => listed.kind == PlaylistKind::Set,
            (PlaylistFilter::Queries, Tile::Query(_)) => true,
            _ => false,
        }
    }

    /// Shown when there isn't anything that the filter shows.
    fn empty(self) -> &'static str {
        match self {
            PlaylistFilter::All => "There are no playlists or queries yet.",
            PlaylistFilter::Lists => "There are no Lists yet.",
            PlaylistFilter::Sets => "There are no Sets yet.",
            PlaylistFilter::Queries => "There are no queries yet.",
        }
    }
}

/// A playlist, with its image, or a query, in the tab's grid.
#[derive(Debug, Clone, PartialEq)]
enum Tile {
    Playlist(Option<Image>, Listed),
    Query(QueryFile),
}

impl Tile {
    fn name(&self) -> &str {
        match self {
            Tile::Playlist(_, listed) => listed.name.as_str(),
            Tile::Query(file) => file.as_str(),
        }
    }

    /// Distinguishes tiles that have the same name.
    fn file(&self) -> &str {
        match self {
            Tile::Playlist(_, listed) => listed.file.as_str(),
            Tile::Query(file) => file.as_str(),
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Tile::Playlist(_, listed) => kind_label(listed.kind),
            Tile::Query(_) => "Query",
        }
    }

    fn view(&self) -> View {
        match self {
            Tile::Playlist(_, listed) => View::Playlist(listed.file.clone()),
            Tile::Query(file) => View::Query(file.clone()),
        }
    }

    fn item(&self) -> Enqueue {
        match self {
            Tile::Playlist(_, Listed { file, name, kind }) => Enqueue::playlist(*kind, file.clone(), name.clone()),
            Tile::Query(file) => Enqueue::Query(file.clone()),
        }
    }

    /// Every playlist and query, by name, ignoring the case of ASCII letters, then by file name.
    fn all(data_dir: &Path) -> io::Result<Vec<Self>> {
        let playlists = PlaylistFile::all(data_dir)?.into_iter()
            .map(|listed| Tile::Playlist(Image::read(&listed.file, data_dir), listed));
        let queries = QueryFile::all(data_dir)?.into_iter().map(Tile::Query);
        let mut tiles: Vec<Tile> = playlists.chain(queries).collect();
        tiles.sort_by_cached_key(|tile| (tile.name().to_ascii_lowercase(), tile.file().to_owned()));
        Ok(tiles)
    }
}

/// The tab's state, shared between its controls in the tab bar and its grid. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct PlaylistsTab {
    /// The filter in use. It isn't saved, and every visit to the tab starts with every playlist
    /// shown.
    filter: Signal<PlaylistFilter>,
    /// Whether the popup for a new playlist is open. The grid shows it, as a popup can't be within
    /// the tab bar.
    creating: Signal<bool>,
}

impl PlaylistsTab {
    pub(super) fn new() -> Self {
        PlaylistsTab { filter: Signal::new(PlaylistFilter::default()), creating: Signal::new(false) }
    }

    /// Shows every playlist again.
    pub(super) fn reset(mut self) {
        if *self.filter.peek() != PlaylistFilter::default() {
            self.filter.set(PlaylistFilter::default());
        }
    }
}

/// Counts changes to playlists, wherever they were made, so that anything showing them reads them
/// again. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct PlaylistChanges(Signal<u64>);

impl PlaylistChanges {
    pub(super) fn new() -> Self {
        PlaylistChanges(Signal::new(0))
    }

    /// Reads the count, so that the caller, such as a query's `make`, runs again when it changes.
    pub(super) fn track(self) {
        self.0.read();
    }

    pub(super) fn changed(mut self) {
        self.0 += 1;
    }
}

/// A change to a playlist's entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EntryChange {
    /// A List's entry takes the place of another.
    Move { from: EntryRef, to: EntryRef },
    Remove(Removal),
}

/// Changes playlists' entries in the background, from their pages or the menu. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct PlaylistEditor {
    library: CopyValue<SharedLibrary>,
    notices: NoticeList,
    changes: PlaylistChanges,
}

impl PlaylistEditor {
    pub(super) fn use_new() -> Self {
        let library = use_context::<SharedLibrary>();
        PlaylistEditor {
            library: use_hook(move || CopyValue::new(library)),
            notices: use_context(),
            changes: use_context(),
        }
    }

    /// Changes a playlist's entries. This continues even if what asked, such as the menu, closes.
    /// Playlists are read again even if it fails, as the file may have changed since it was shown.
    pub(super) fn change(self, file: PlaylistFile, change: EntryChange) {
        let library = self.library.read().clone();
        let PlaylistEditor { mut notices, changes, .. } = self;
        spawn_forever(async move {
            let result = library.query(move |library| match change {
                EntryChange::Move { from, to } => file.move_entry(&from, &to, library),
                EntryChange::Remove(removal) => file.remove(&removal, library).map(drop),
            }).await;
            if let Err(error) = result {
                notices.error(format!("can't change the playlist: {error}"));
            }
            changes.changed();
        });
    }
}

/// A playlist's image, as its file name within the playlists' directory, and a version that changes
/// whenever it is replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Image {
    name: PathBuf,
    version: u64,
}

impl Image {
    /// Reads which image a playlist has, and when it was last changed.
    pub(super) fn read(file: &PlaylistFile, data_dir: &Path) -> Option<Self> {
        let path = file.image(data_dir)?;
        let modified = fs::metadata(&path).ok()?.modified().ok()?;
        let version = modified.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        Some(Image { name: path.file_name()?.into(), version: version as u64 })
    }
}

/// A playlist's image, or a placeholder.
#[component]
pub(super) fn PlaylistImage(image: Option<Image>, class: &'static str) -> Element {
    rsx! {
        ArtworkImage {
            path: image.as_ref().map(|image| image.name.clone()),
            version: image.as_ref().map(|image| image.version),
            source: Source::Playlists,
            class,
        }
    }
}

/// The kind of a playlist, as shown in the interface.
pub(super) fn kind_label(kind: PlaylistKind) -> &'static str {
    match kind {
        PlaylistKind::List => "List",
        PlaylistKind::Set => "Set",
    }
}

/// `count` of something, such as `1 track` or `2 tracks`.
pub(super) fn count(count: usize, singular: &str) -> String {
    match count {
        1 => format!("1 {singular}"),
        _ => format!("{count} {singular}s"),
    }
}

/// Says how many entries of a playlist are hidden, because they aren't in the library.
fn missing_text(missing: usize) -> String {
    match missing {
        1 => "1 track isn't shown, because it isn't in the library.".to_owned(),
        _ => format!("{missing} tracks aren't shown, because they aren't in the library."),
    }
}

/// Chooses which kinds of playlist are shown, and creates new ones.
#[component]
pub(super) fn PlaylistFilterControls() -> Element {
    let PlaylistsTab { mut filter, mut creating } = use_context();

    rsx! {
        div { class: "sort filter",
            for each in PlaylistFilter::ALL {
                button {
                    key: "{each.label()}",
                    class: if each == filter() { "tab open" } else { "tab" },
                    onclick: move |_| filter.set(each),
                    {each.label()}
                }
            }
            button { class: "tab new", title: "Create a playlist", onclick: move |_| creating.set(true), "New" }
        }
    }
}

/// Every List and Set that the filter shows, by name.
#[component]
pub(super) fn PlaylistGrid() -> Element {
    let navigator = use_context::<Navigator>();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let PlaylistsTab { filter, mut creating } = use_context();
    let changes = use_context::<PlaylistChanges>();
    let tiles = use_query(move || {
        changes.track();
        |library: &mut Library| Tile::all(library.data_dir())
    });

    rsx! {
        div { class: "page",
            if creating() {
                NewPlaylistPopup { onclose: move |_| creating.set(false) }
            }
            {loaded(&tiles.read(), |tiles: &Vec<Tile>| {
                let filter = filter();
                let shown: Vec<&Tile> = tiles.iter().filter(|tile| filter.shows(tile)).collect();
                rsx! {
                    if shown.is_empty() {
                        div { class: "status", {filter.empty()} }
                    }
                    div { class: "grid",
                        for tile in shown {
                            button {
                                // Playlists and queries are in different directories.
                                key: "{tile.label()}/{tile.file()}",
                                class: "tile",
                                onclick: {
                                    let view = tile.view();
                                    move |_| navigator.open(view.clone())
                                },
                                oncontextmenu: item_menu.opener(tile.item()),
                                draggable: "true",
                                ondragstart: library_drag.starter(tile.item()),
                                ondragend: library_drag.ender(),
                                match tile {
                                    Tile::Playlist(image, _) => rsx! {
                                        PlaylistImage { image: image.clone(), class: "tile-image" }
                                    },
                                    // Queries' images come later.
                                    Tile::Query(_) => rsx! { PlaylistImage { image: None, class: "tile-image" } },
                                }
                                div { class: "tile-title", "{tile.name()}" }
                                div { class: "tile-detail", {tile.label()} }
                            }
                        }
                    }
                }
            })}
        }
    }
}

/// Asks for a playlist's name and, if `choose_kind`, whether it is a List or a Set. The popup stays
/// open until its owner closes it, so that `error` can say why the name wasn't accepted.
#[component]
pub(super) fn NamePopup(
    title: &'static str,
    confirm: &'static str,
    initial: String,
    choose_kind: bool,
    error: Signal<Option<String>>,
    onsubmit: EventHandler<(PlaylistName, PlaylistKind)>,
    oncancel: EventHandler,
) -> Element {
    let mut name = use_signal(|| initial.clone());
    let mut kind = use_signal(|| PlaylistKind::List);

    rsx! {
        // The name's field takes focus instead of the popup.
        Popup { title, oncancel, focused_field: true,
            form {
                class: "popup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    match PlaylistName::new(&name()) {
                        Ok(name) => onsubmit.call((name, kind())),
                        Err(refused) => error.set(Some(refused.to_string())),
                    }
                },
                input {
                    r#type: "text",
                    placeholder: "Name",
                    value: name,
                    autofocus: true,
                    oninput: move |event| {
                        name.set(event.value());
                        error.set(None);
                    },
                }
                if choose_kind {
                    div { class: "popup-choice",
                        for each in [PlaylistKind::List, PlaylistKind::Set] {
                            label { key: "{kind_label(each)}",
                                input {
                                    r#type: "radio",
                                    name: "kind",
                                    checked: kind() == each,
                                    onchange: move |_| kind.set(each),
                                }
                                {kind_label(each)}
                            }
                        }
                    }
                }
                PopupError { error: error() }
                PopupButtons { confirm, oncancel }
            }
        }
    }
}

/// Creates an empty playlist, then opens its page. `onclose` is called when it is cancelled or the
/// playlist is created.
#[component]
fn NewPlaylistPopup(onclose: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let changes = use_context::<PlaylistChanges>();
    let mut error = use_signal(|| None::<String>);

    rsx! {
        NamePopup {
            title: "New playlist",
            confirm: "Create",
            initial: String::new(),
            choose_kind: true,
            error,
            oncancel: onclose,
            onsubmit: move |(name, kind): (PlaylistName, PlaylistKind)| {
                let library = library.clone();
                spawn(async move {
                    let created = library.query(move |library| kind.create(name, library)).await;
                    match created {
                        Ok(file) => {
                            changes.changed();
                            onclose.call(());
                            navigator.open(View::Playlist(file));
                        },
                        Err(refused) => error.set(Some(refused.to_string())),
                    }
                });
            },
        }
    }
}

struct PlaylistDetails {
    name: PlaylistName,
    kind: PlaylistKind,
    image: Option<Image>,
    /// The tracks that are in the library, each with its entry.
    tracks: Vec<(EntryRef, Arc<Play>)>,
    /// How many entries were left out, because they aren't in the library.
    missing: usize,
    unknown_type: Option<UnknownType>,
}

/// A popup that a playlist's page can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PagePopup {
    Rename,
    Delete,
}

/// A List's tracks in order, or a Set's grouped by album. Its name and image can be changed, and it
/// can be deleted.
#[component]
pub(super) fn PlaylistPage(file: PlaylistFile) -> Element {
    let rows = Rows {
        navigator: use_context(),
        enqueuer: use_context(),
        item_menu: use_context(),
        editor: PlaylistEditor::use_new(),
        file: use_hook({
            let file = file.clone();
            move || CopyValue::new(file)
        }),
        drag: use_signal(|| None),
        library_drag: use_context(),
    };
    let mut popup = use_signal(|| None::<PagePopup>);
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let is_open = sidebar_playlist.opened().is_some_and(|opened| opened.file == file);
    // Read again whenever a playlist changes, such as this one's image.
    let changes = use_context::<PlaylistChanges>();
    let details = use_query({
        let file = file.clone();
        move || {
            changes.track();
            let file = file.clone();
            move |library: &mut Library| -> Result<_, storage::Error> {
                let (playlist, unknown_type) = file.read(library)?;
                let found = playlist.entry_tracks(library)?;
                let missing = found.iter().filter(|track| track.is_none()).count();
                let tracks = playlist.entries().iter().zip(found).enumerate()
                    .filter_map(|(index, (path, track))| {
                        Some((EntryRef { index, path: path.clone() }, track?))
                    })
                    .collect();
                Ok(PlaylistDetails {
                    name: playlist.name().clone(),
                    kind: playlist.kind(),
                    image: Image::read(&file, library.data_dir()),
                    tracks,
                    missing,
                    unknown_type,
                })
            }
        }
    });

    rsx! {
        div { class: "page",
            {loaded(&details.read(), |PlaylistDetails { name, kind, image, tracks, missing, unknown_type }| {
                let item = Enqueue::playlist(*kind, file.clone(), name.clone());
                let open_menu = rows.item_menu.opener(item.clone());
                let kind_label = kind_label(*kind);
                let summary = TrackSummary::of(tracks.iter().map(|(_, track)| *track.duration()));
                rsx! {
                    match popup() {
                        Some(PagePopup::Rename) => rsx! {
                            RenamePopup {
                                file: file.clone(),
                                name: name.clone(),
                                onclose: move |_| popup.set(None),
                                onrenamed: move |_| changes.changed(),
                            }
                        },
                        Some(PagePopup::Delete) => rsx! {
                            DeletePopup { file: file.clone(), name: name.clone(), onclose: move |_| popup.set(None) }
                        },
                        None => rsx! {},
                    }
                    // Its background, image, name and buttons open the playlist's menu, as on an
                    // album's page. Tracks and Set headings open their own.
                    div {
                        class: "album-page",
                        oncontextmenu: open_menu,
                        BackButton {}
                        div { class: "album-header",
                            ImagePicker {
                                file: file.clone(),
                                image: image.clone(),
                                onchange: move |_| changes.changed(),
                            }
                            div { class: "album-info",
                                h1 { "{name}" }
                                div { class: "detail", {kind_label} }
                                div { class: "detail", "{summary}" }
                            }
                            div { class: "album-actions",
                                div { class: "play-buttons",
                                    button {
                                        class: "action",
                                        disabled: is_open,
                                        title: if is_open { "Already open in the sidebar" } else { "Edit it in place of the queue" },
                                        onclick: {
                                            let file = file.clone();
                                            move |_| sidebar_playlist.open(file.clone())
                                        },
                                        "Edit in sidebar"
                                    }
                                    button {
                                        class: "action",
                                        onclick: move |_| popup.set(Some(PagePopup::Rename)),
                                        "Rename"
                                    }
                                    button {
                                        class: "action",
                                        onclick: move |_| popup.set(Some(PagePopup::Delete)),
                                        "Delete"
                                    }
                                }
                                EnqueueButtons { item }
                            }
                        }
                        if let Some(UnknownType { value, .. }) = unknown_type {
                            div { class: "status",
                                "This playlist's type, {value}, isn't recognised, so it is read as a List."
                            }
                        }
                        if *missing > 0 {
                            div { class: "status missing-entries",
                                span { {missing_text(*missing)} }
                                button {
                                    class: "action",
                                    onclick: move |_| rows.change(EntryChange::Remove(Removal::Missing)),
                                    "Remove missing tracks"
                                }
                            }
                        } else if tracks.is_empty() {
                            div { class: "status", "This {kind_label} is empty." }
                        }
                        match kind {
                            PlaylistKind::List => rows.list(tracks),
                            PlaylistKind::Set => rows.set(tracks),
                        }
                    }
                }
            })}
        }
    }
}

/// Renames a playlist. That moves its file, so the page is replaced by the new file's.
/// `onrenamed` is called first, to read the playlist again in case its file is the same.
#[component]
fn RenamePopup(
    file: PlaylistFile,
    name: PlaylistName,
    onclose: EventHandler,
    onrenamed: EventHandler,
) -> Element {
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let mut error = use_signal(|| None::<String>);

    rsx! {
        NamePopup {
            title: "Rename playlist",
            confirm: "Rename",
            initial: name.to_string(),
            choose_kind: false,
            error,
            oncancel: onclose,
            onsubmit: move |(name, _)| {
                let (library, file, old) = (library.clone(), file.clone(), file.clone());
                spawn(async move {
                    match library.query(move |library| file.rename(name, library)).await {
                        Ok(renamed) => {
                            // Before it is read again, so that it reads the new file.
                            sidebar_playlist.renamed(&old, renamed.clone());
                            onrenamed.call(());
                            onclose.call(());
                            navigator.replace(View::Playlist(renamed));
                        },
                        Err(refused) => error.set(Some(refused.to_string())),
                    }
                });
            },
        }
    }
}

/// Deletes a playlist and its image permanently, once confirmed. If its page is open, it goes back.
#[component]
pub(super) fn DeletePopup(file: PlaylistFile, name: PlaylistName, onclose: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let changes = use_context::<PlaylistChanges>();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let mut error = use_signal(|| None::<String>);

    rsx! {
        Popup { title: "Delete playlist", oncancel: onclose,
            form {
                class: "popup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    let (library, file) = (library.clone(), file.clone());
                    spawn(async move {
                        let page = View::Playlist(file.clone());
                        let is_open = sidebar_playlist.opened().is_some_and(|opened| opened.file == file);
                        match library.query(move |library| file.delete(library.data_dir())).await {
                            Ok(()) => {
                                // The queue comes back, rather than failing to read it again.
                                if is_open {
                                    sidebar_playlist.close();
                                }
                                onclose.call(());
                                // Left first, so that the page isn't read again without its file.
                                if navigator.current() == page {
                                    navigator.back();
                                }
                                changes.changed();
                            },
                            Err(failed) => error.set(Some(failed.to_string())),
                        }
                    });
                },
                p { "{name} will be deleted, with its image. This can't be undone." }
                PopupError { error: error() }
                PopupButtons { confirm: "Delete", oncancel: onclose }
            }
        }
    }
}

/// A playlist's image, which picks a new one with the system's file picker when selected, and a
/// button to remove it. `onchange` is called once it has changed.
#[component]
fn ImagePicker(file: PlaylistFile, image: Option<Image>, onchange: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let notices = use_context::<NoticeList>();
    let has_image = image.is_some();

    rsx! {
        div { class: "image-picker",
            label { title: "Choose an image",
                input {
                    r#type: "file",
                    accept: ".jpg,.jpeg,.png,.webp,.svg",
                    onchange: {
                        let (library, file) = (library.clone(), file.clone());
                        move |event: FormEvent| {
                            let Some(source) = event.files().first().map(|picked| picked.path()) else {
                                return;
                            };
                            let file = file.clone();
                            change_image(library.clone(), notices, onchange, move |library| {
                                file.set_image(library.data_dir(), &source).map(drop)
                            });
                        }
                    },
                }
                PlaylistImage { image, class: "album-cover" }
            }
            if has_image {
                button {
                    class: "remove-image",
                    title: "Remove the image",
                    onclick: {
                        let (library, file) = (library.clone(), file.clone());
                        move |_| {
                            let file = file.clone();
                            change_image(library.clone(), notices, onchange, move |library| {
                                Ok(file.remove_image(library.data_dir())?)
                            });
                        }
                    },
                    "×"
                }
            }
        }
    }
}

/// Changes a playlist's image in the background, then calls `onchange`, or says why it couldn't.
fn change_image(
    library: SharedLibrary,
    mut notices: NoticeList,
    onchange: EventHandler,
    change: impl FnOnce(&mut Library) -> Result<(), PlaylistError> + Send + 'static,
) {
    spawn(async move {
        match library.query(change).await {
            Ok(()) => onchange.call(()),
            Err(error) => notices.error(format!("can't change the playlist's image: {error}")),
        }
    });
}

/// A List's row being dragged onto another, to take its place.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RowDrag {
    from: EntryRef,
    /// Which row it is, among those shown.
    row: usize,
    /// The row that it is over, which it would take the place of.
    over: Option<usize>,
}

/// What a playlist's rows and headings need to open pages and menus, queue tracks, and change the
/// playlist. Cheap to copy.
#[derive(Clone, Copy)]
struct Rows {
    navigator: Navigator,
    enqueuer: Enqueuer,
    item_menu: ItemMenu,
    editor: PlaylistEditor,
    file: CopyValue<PlaylistFile>,
    drag: Signal<Option<RowDrag>>,
    /// Rows and headings can also be dropped on the queue.
    library_drag: LibraryDrag,
}

impl Rows {
    /// Opens a page from within a row, without also selecting the row.
    fn open(self, view: View) -> impl FnMut(MouseEvent) {
        move |event| {
            event.stop_propagation();
            self.navigator.open(view.clone());
        }
    }

    /// Adds a track to the queue alone.
    fn enqueue(self, track: &Play) -> impl FnMut(MouseEvent) + use<> {
        let item = Enqueue::Track(track.path().clone());
        move |_| self.enqueuer.push(item.clone())
    }

    fn change(self, change: EntryChange) {
        self.editor.change(self.file.read().clone(), change);
    }

    /// An `oncontextmenu` handler for an item, which can remove it from the playlist.
    fn menu(self, item: Enqueue, removal: Removal) -> impl FnMut(MouseEvent) + use<> {
        let remove = Remove::FromPlaylist(self.file.read().clone(), removal);
        self.item_menu.removable_opener(item, remove)
    }

    /// A button, shown while its row or heading is hovered, that removes entries.
    fn remove_button(self, removal: Removal, title: &'static str) -> Element {
        rsx! {
            button {
                class: "remove",
                title,
                onclick: move |event| {
                    // Otherwise, the row would also be selected.
                    event.stop_propagation();
                    self.change(EntryChange::Remove(removal.clone()));
                },
                "×"
            }
        }
    }

    /// Where a row being dragged would go, if it is over this row.
    fn drop_class(self, row: usize) -> &'static str {
        match &*self.drag.read() {
            Some(RowDrag { row: from, over: Some(over), .. }) if *over == row && *from < row => "drop-after",
            Some(RowDrag { row: from, over: Some(over), .. }) if *over == row && *from > row => "drop-before",
            _ => "",
        }
    }

    fn list(self, tracks: &[(EntryRef, Arc<Play>)]) -> Element {
        list_tracks(tracks, self)
    }

    fn set(self, tracks: &[(EntryRef, Arc<Play>)]) -> Element {
        set_tracks(tracks, self)
    }
}

/// A List's tracks, in order, with their covers, album artists and albums in columns, as in the
/// History tab. A track's own artist follows its title if it differs from the album artist. Each is
/// added to the queue alone when selected, and can be dragged onto another to take its place.
fn list_tracks(tracks: &[(EntryRef, Arc<Play>)], mut rows: Rows) -> Element {
    rsx! {
        ol { class: "tracks",
            for (row, (entry, track)) in tracks.iter().enumerate() {
                li { key: "{row}",
                    div {
                        class: "track list-track {rows.drop_class(row)}",
                        title: rows.enqueuer.add_title(),
                        draggable: "true",
                        onclick: rows.enqueue(track),
                        oncontextmenu: rows.menu(Enqueue::Track(track.path().clone()), Removal::Entry(entry.clone())),
                        // It can be dropped on another row, or on the queue.
                        ondragstart: {
                            let from = entry.clone();
                            let mut start = rows.library_drag.starter(Enqueue::Track(track.path().clone()));
                            move |event| {
                                rows.drag.set(Some(RowDrag { from: from.clone(), row, over: None }));
                                start(event);
                            }
                        },
                        ondragend: {
                            let mut end = rows.library_drag.ender();
                            move |event| {
                                rows.drag.set(None);
                                end(event);
                            }
                        },
                        ondragover: move |event| {
                            // Allows the drop.
                            event.prevent_default();
                            let current = rows.drag.peek().clone();
                            if let Some(current) = current && current.over != Some(row) {
                                rows.drag.set(Some(RowDrag { over: Some(row), ..current }));
                            }
                        },
                        ondrop: {
                            let to = entry.clone();
                            move |event| {
                                event.prevent_default();
                                if let Some(RowDrag { from, row: from_row, .. }) = rows.drag.take()
                                    && from_row != row
                                {
                                    rows.change(EntryChange::Move { from, to: to.clone() });
                                }
                            }
                        },
                        span { class: "number", "{row + 1}" }
                        ArtworkImage {
                            path: track.album().cover().map(|cover| cover.to_path_buf()),
                            class: "list-cover",
                        }
                        span { class: "track-title",
                            "{track.title()}"
                            if *track.artist_text() != *track.artist().name() {
                                span { class: "detail", " - {track.artist_text()}" }
                            }
                        }
                        span {
                            class: "link detail",
                            onclick: rows.open(View::Artist(track.artist().dir().clone())),
                            "{track.artist().name()}"
                        }
                        span {
                            class: "link detail",
                            onclick: rows.open(View::Album(track.album().dir().clone())),
                            "{track.album().title()}"
                        }
                        span { class: "time", {format_time(*track.duration())} }
                        {rows.remove_button(Removal::Entry(entry.clone()), "Remove from the playlist")}
                    }
                }
            }
        }
    }
}

/// A Set's tracks, which are in library order, grouped by album artist and then by album, each
/// beside its image and name. Each track is added to the queue alone when selected. Tracks, albums
/// and artists can be removed.
fn set_tracks(tracks: &[(EntryRef, Arc<Play>)], rows: Rows) -> Element {
    rsx! {
        div { class: "set-groups",
            for group in tracks.chunk_by(|(_, a), (_, b)| a.artist_dir() == b.artist_dir()) {
                {artist_group(group, rows)}
            }
        }
    }
}

/// An album artist's tracks in a Set, grouped by album. Never empty.
fn artist_group(group: &[(EntryRef, Arc<Play>)], rows: Rows) -> Element {
    let artist = group[0].1.artist();
    let removal = Removal::Artist(artist.dir().clone());

    rsx! {
        div { key: "{artist.dir()}", class: "set-group",
            div {
                class: "set-heading",
                oncontextmenu: rows.menu(Enqueue::Artist(artist.dir().clone()), removal.clone()),
                draggable: "true",
                ondragstart: rows.library_drag.starter(Enqueue::Artist(artist.dir().clone())),
                ondragend: rows.library_drag.ender(),
                ArtworkImage {
                    path: artist.mug().map(|mug| mug.to_path_buf()),
                    class: "set-image",
                }
                button {
                    class: "link",
                    onclick: rows.open(View::Artist(artist.dir().clone())),
                    "{artist.name()}"
                }
                {rows.remove_button(removal.clone(), "Remove the artist's tracks from the playlist")}
            }
            div { class: "set-albums",
                for album_tracks in group.chunk_by(|(_, a), (_, b)| a.album_dir() == b.album_dir()) {
                    {album_group(album_tracks, rows)}
                }
            }
        }
    }
}

/// An album's tracks in a Set. Never empty.
fn album_group(group: &[(EntryRef, Arc<Play>)], rows: Rows) -> Element {
    let first = &group[0].1;
    let (album, artist) = (first.album(), first.artist());
    let removal = Removal::Album(album.dir().clone());
    let discs = several_discs(group.iter().map(|(_, track)| track.track()));

    rsx! {
        div { key: "{album.dir()}", class: "set-group",
            div {
                class: "set-heading",
                oncontextmenu: rows.menu(Enqueue::Album(album.dir().clone()), removal.clone()),
                draggable: "true",
                ondragstart: rows.library_drag.starter(Enqueue::Album(album.dir().clone())),
                ondragend: rows.library_drag.ender(),
                ArtworkImage {
                    path: album.cover().map(|cover| cover.to_path_buf()),
                    class: "set-image",
                }
                button {
                    class: "link",
                    onclick: rows.open(View::Album(album.dir().clone())),
                    "{album.title()}"
                }
                {rows.remove_button(removal.clone(), "Remove the album's tracks from the playlist")}
            }
            ol { class: "tracks set-tracks",
                for (entry, track) in group {
                    li { key: "{track.path()}",
                        div {
                            class: "track set-track",
                            title: rows.enqueuer.add_title(),
                            onclick: rows.enqueue(track),
                            oncontextmenu: rows.menu(Enqueue::Track(track.path().clone()), Removal::Entry(entry.clone())),
                            draggable: "true",
                            ondragstart: rows.library_drag.starter(Enqueue::Track(track.path().clone())),
                            ondragend: rows.library_drag.ender(),
                            span { class: "number", {track_number(track, discs)} }
                            span { class: "track-title",
                                "{track.title()}"
                                if *track.artist_text() != *artist.name() {
                                    span { class: "detail", " - {track.artist_text()}" }
                                }
                            }
                            span { class: "time", {format_time(*track.duration())} }
                            {rows.remove_button(Removal::Entry(entry.clone()), "Remove from the playlist")}
                        }
                    }
                }
            }
        }
    }
}
