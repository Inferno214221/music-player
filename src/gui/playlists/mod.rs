//! The Playlists tab, with Lists, Sets and queries together, and what playlists' and queries'
//! pages share, such as renaming, deleting and changing images.

pub(super) mod page;
pub(super) mod queries;

use std::{fs, io, path::{Path, PathBuf}, time::UNIX_EPOCH};

use dioxus::{core::spawn_forever, prelude::*};
use tokio::sync::watch;

use super::{
    components::{
        artwork::{ArtworkImage, Source},
        icons::{Icon, ThemeIcon},
        item_menu::ItemMenu,
        notices::NoticeList,
        popup::{Popup, PopupButtons, PopupError},
        search::SearchControls,
    },
    library::{LibraryDrag, LibrarySettings, SharedLibrary, loaded, use_query},
    navigation::{Navigator, Page, View},
    sidebar::playlist::SidebarPlaylist,
};
use crate::{
    app_data::Settings,
    library::Library,
    model::ArcPath,
    playlist::{EntryRef, Listed, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName, Removal},
    query::QueryFile,
    queue::Enqueue,
};
#[cfg(not(desktop))]
use crate::platform::{Pickers, SystemPickers};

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

    /// The library's setting that the filter is saved as.
    const SETTING: &str = "playlists.filter";

    fn label(self) -> &'static str {
        match self {
            PlaylistFilter::All => "All",
            PlaylistFilter::Lists => "Lists",
            PlaylistFilter::Sets => "Sets",
            PlaylistFilter::Queries => "Queries",
        }
    }

    /// The name that it is saved as.
    fn name(self) -> &'static str {
        match self {
            PlaylistFilter::All => "all",
            PlaylistFilter::Lists => "lists",
            PlaylistFilter::Sets => "sets",
            PlaylistFilter::Queries => "queries",
        }
    }

    /// The kind that the filter shows, which is created by default while it's in use. Every kind
    /// is shown without one.
    fn new_kind(self) -> Option<NewKind> {
        match self {
            PlaylistFilter::All => None,
            PlaylistFilter::Lists => Some(NewKind::Playlist(PlaylistKind::List)),
            PlaylistFilter::Sets => Some(NewKind::Playlist(PlaylistKind::Set)),
            PlaylistFilter::Queries => Some(NewKind::Query),
        }
    }

    /// The library's last filter, or every playlist if none was saved or it can't be read.
    pub(super) fn load(settings: &mut Settings) -> Self {
        settings.get(Self::SETTING).ok().flatten()
            .and_then(|name| Self::ALL.into_iter().find(|filter| filter.name() == name))
            .unwrap_or_default()
    }

    /// Saves this as the library's filter, in the background.
    fn save(self, settings: &LibrarySettings, notices: NoticeList) {
        settings.save_later(notices, Self::SETTING, self.name().to_owned(), "the playlist filter");
    }

    fn shows(self, tile: &Tile) -> bool {
        match (self, &tile.of) {
            (PlaylistFilter::All, _) => true,
            (PlaylistFilter::Lists, Tiled::Playlist(listed)) => listed.kind == PlaylistKind::List,
            (PlaylistFilter::Sets, Tiled::Playlist(listed)) => listed.kind == PlaylistKind::Set,
            (PlaylistFilter::Queries, Tiled::Query(_)) => true,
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

/// A playlist or query in the tab's grid, with its image.
#[derive(Debug, Clone, PartialEq)]
struct Tile {
    image: Option<Image>,
    of: Tiled,
}

/// What a tile is.
#[derive(Debug, Clone, PartialEq)]
enum Tiled {
    Playlist(Listed),
    Query(QueryFile),
}

impl Tile {
    fn name(&self) -> &str {
        match &self.of {
            Tiled::Playlist(listed) => listed.name.as_str(),
            Tiled::Query(file) => file.as_str(),
        }
    }

    /// Distinguishes tiles that have the same name.
    fn file(&self) -> &str {
        match &self.of {
            Tiled::Playlist(listed) => listed.file.as_str(),
            Tiled::Query(file) => file.as_str(),
        }
    }

    fn label(&self) -> &'static str {
        match &self.of {
            Tiled::Playlist(listed) => kind_label(listed.kind),
            Tiled::Query(_) => "Query",
        }
    }

    fn saved(&self) -> SavedFile {
        match &self.of {
            Tiled::Playlist(listed) => SavedFile::Playlist(listed.file.clone()),
            Tiled::Query(file) => SavedFile::Query(file.clone()),
        }
    }

    fn item(&self) -> Enqueue {
        match &self.of {
            Tiled::Playlist(Listed { file, name, kind }) => Enqueue::playlist(*kind, file.clone(), name.clone()),
            Tiled::Query(file) => Enqueue::Query(file.clone()),
        }
    }

    /// Every playlist and query, by name, ignoring the case of ASCII letters, then by file name.
    fn all(data_dir: &Path) -> io::Result<Vec<Self>> {
        let playlists = PlaylistFile::all(data_dir)?.into_iter().map(Tiled::Playlist);
        let queries = QueryFile::all(data_dir)?.into_iter().map(Tiled::Query);
        let mut tiles: Vec<Tile> = playlists.chain(queries)
            .map(|of| {
                let mut tile = Tile { image: None, of };
                tile.image = Image::read(&tile.saved(), data_dir);
                tile
            })
            .collect();
        tiles.sort_by_cached_key(|tile| (tile.name().to_ascii_lowercase(), tile.file().to_owned()));
        Ok(tiles)
    }
}

/// The tab's state, shared between its controls in the tab bar and its grid. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct PlaylistsTab {
    /// The filter in use, which is saved for the library whenever it's chosen.
    filter: Signal<PlaylistFilter>,
    /// Whether the popup for a new playlist is open. The grid shows it, as a popup can't be within
    /// the tab bar.
    creating: Signal<bool>,
}

impl PlaylistsTab {
    /// The tab, starting with the filter that was saved.
    pub(super) fn new(filter: PlaylistFilter) -> Self {
        PlaylistsTab { filter: Signal::new(filter), creating: Signal::new(false) }
    }

    /// Uses `chosen` as the filter, and saves it.
    fn choose(mut self, chosen: PlaylistFilter, settings: &LibrarySettings, notices: NoticeList) {
        if *self.filter.peek() != chosen {
            self.filter.set(chosen);
            chosen.save(settings, notices);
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

    /// Counts every change to generated images, which are made after what asked for them, for as
    /// long as the calling component exists.
    pub(super) fn use_following(self, images_changed: watch::Receiver<u64>) {
        use_future(move || {
            let mut images_changed = images_changed.clone();
            async move {
                while images_changed.changed().await.is_ok() {
                    self.changed();
                }
            }
        });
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
    source: Source,
    name: ArcPath,
    version: u64,
    /// Whether it was generated from the covers, rather than chosen.
    generated: bool,
}

impl Image {
    /// Reads which image a playlist or query has, and when it was last changed: the one chosen for
    /// it, or else the one generated from its covers.
    pub(super) fn read(file: &SavedFile, data_dir: &Path) -> Option<Self> {
        let (path, generated) = match file.image(data_dir) {
            Some(chosen) => (chosen, false),
            None => (file.generated_image(data_dir)?, true),
        };
        let modified = fs::metadata(&path).ok()?.modified().ok()?;
        let version = modified.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        let name = Path::new(path.file_name()?).into();
        Some(Image { source: file.source(), name, version: version as u64, generated })
    }

    /// Whether it was chosen, so that it can be removed.
    fn is_chosen(&self) -> bool {
        !self.generated
    }
}

/// A playlist's or query's image, or a placeholder.
#[component]
pub(super) fn PlaylistImage(image: Option<Image>, class: &'static str) -> Element {
    rsx! {
        ArtworkImage {
            path: image.as_ref().map(|image| image.name.clone()),
            version: image.as_ref().map(|image| image.version),
            source: image.as_ref().map_or(Source::Playlists, |image| image.source),
            class,
        }
    }
}

/// A playlist's or query's file. Both are renamed, deleted and given images in the same ways.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SavedFile {
    Playlist(PlaylistFile),
    Query(QueryFile),
}

impl SavedFile {
    /// What it is, as in "Rename Playlist", in title case.
    pub(super) fn noun(&self) -> &'static str {
        match self {
            SavedFile::Playlist(_) => "Playlist",
            SavedFile::Query(_) => "Query",
        }
    }

    /// Its page.
    pub(super) fn view(&self) -> View {
        match self {
            SavedFile::Playlist(file) => View::Playlist(file.clone()),
            SavedFile::Query(file) => View::Query(file.clone()),
        }
    }

    /// Where its image is served from.
    fn source(&self) -> Source {
        match self {
            SavedFile::Playlist(_) => Source::Playlists,
            SavedFile::Query(_) => Source::Queries,
        }
    }

    fn image(&self, data_dir: &Path) -> Option<PathBuf> {
        match self {
            SavedFile::Playlist(file) => file.image(data_dir),
            SavedFile::Query(file) => file.image(data_dir),
        }
    }

    fn generated_image(&self, data_dir: &Path) -> Option<PathBuf> {
        match self {
            SavedFile::Playlist(file) => file.generated_image(data_dir),
            SavedFile::Query(file) => file.generated_image(data_dir),
        }
    }

    fn set_image(&self, data_dir: &Path, source: &Path) -> Result<PathBuf, PlaylistError> {
        match self {
            SavedFile::Playlist(file) => file.set_image(data_dir, source),
            SavedFile::Query(file) => file.set_image(data_dir, source),
        }
    }

    /// Removes its chosen image, asking for one generated from its covers in its place.
    fn remove_image(&self, library: &mut Library) -> Result<(), PlaylistError> {
        match self {
            SavedFile::Playlist(file) => file.remove_image(library),
            SavedFile::Query(file) => Ok(file.remove_image(library)?),
        }
    }

    /// Gives it a new name, which also names its file, returning the new file.
    fn rename(&self, name: PlaylistName, library: &mut Library) -> Result<Self, PlaylistError> {
        match self {
            SavedFile::Playlist(file) => file.rename(name, library).map(SavedFile::Playlist),
            SavedFile::Query(file) => file.rename(&name, library.data_dir()).map(SavedFile::Query),
        }
    }

    /// Removes its file and image permanently.
    fn delete(&self, library: &mut Library) -> io::Result<()> {
        match self {
            SavedFile::Playlist(file) => file.delete(library),
            SavedFile::Query(file) => file.delete(library.data_dir()),
        }
    }
}

/// What can be created from a name, or converted to a playlist: a List, a Set or a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NewKind {
    Playlist(PlaylistKind),
    Query,
}

impl NewKind {
    /// The kinds of playlist.
    pub(super) const PLAYLISTS: [NewKind; 2] =
        [NewKind::Playlist(PlaylistKind::List), NewKind::Playlist(PlaylistKind::Set)];

    /// Everything that the Playlists tab can create.
    const ALL: [NewKind; 3] =
        [NewKind::Playlist(PlaylistKind::List), NewKind::Playlist(PlaylistKind::Set), NewKind::Query];

    fn label(self) -> &'static str {
        match self {
            NewKind::Playlist(kind) => kind_label(kind),
            NewKind::Query => "Query",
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

/// Searches the playlists, chooses which kinds are shown, and creates new ones.
#[component]
pub(super) fn PlaylistFilterControls() -> Element {
    let tab = use_context::<PlaylistsTab>();
    let PlaylistsTab { filter, mut creating } = tab;
    let settings = use_context::<LibrarySettings>();
    let notices = use_context::<NoticeList>();

    rsx! {
        div { class: "sort filter",
            SearchControls {}
            for each in PlaylistFilter::ALL {
                button {
                    key: "{each.label()}",
                    class: if each == filter() { "choice open" } else { "choice" },
                    onclick: {
                        let settings = settings.clone();
                        move |_| tab.choose(each, &settings, notices)
                    },
                    {each.label()}
                }
            }
            button {
                class: "new",
                title: "New: create a playlist or query",
                onclick: move |_| creating.set(true),
                ThemeIcon { icon: Icon::AddToPlaylist }
            }
        }
    }
}

/// Every List, Set and query that the filter shows and whose name matches the search, by name.
#[component]
pub(super) fn PlaylistGrid() -> Element {
    let navigator = use_context::<Navigator>();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let PlaylistsTab { filter, mut creating } = use_context();
    let search = navigator.search();
    let changes = use_context::<PlaylistChanges>();
    let tiles = use_query(move || {
        changes.track();
        |library: &mut Library| Tile::all(library.data_dir())
    });

    rsx! {
        Page {
            if creating() {
                // Starting with whichever kind the filter shows.
                NewPlaylistPopup { kind: filter().new_kind(), onclose: move |_| creating.set(false) }
            }
            {loaded(&tiles.read(), |tiles: &Vec<Tile>| {
                let filter = filter();
                let search = search.read();
                let shown: Vec<&Tile> = tiles.iter()
                    .filter(|tile| filter.shows(tile) && search.matches(tile.name()))
                    .collect();
                rsx! {
                    if shown.is_empty() {
                        div { class: "status",
                            if search.is_active() { {search.empty("playlists or queries")} } else { {filter.empty()} }
                        }
                    }
                    div { class: "grid",
                        for tile in shown {
                            button {
                                // Playlists and queries are in different directories.
                                key: "{tile.label()}/{tile.file()}",
                                class: "tile",
                                onclick: {
                                    let view = tile.saved().view();
                                    move |_| navigator.open(view.clone())
                                },
                                oncontextmenu: item_menu.opener(tile.item()),
                                draggable: LibraryDrag::DRAGGABLE,
                                ondragstart: library_drag.starter(tile.item()),
                                ondragend: library_drag.ender(),
                                PlaylistImage { image: tile.image.clone(), class: "tile-image" }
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

/// Asks for a name and, if there are any `kinds`, which of them to create, starting with
/// `initial_kind` if it's one of them, or else the first. Without any, the kind that it submits is
/// meaningless. The popup stays open until its owner closes it, so that `error` can say why the
/// name wasn't accepted.
#[component]
pub(super) fn NamePopup(
    title: String,
    confirm: &'static str,
    initial: String,
    #[props(default)] kinds: &'static [NewKind],
    initial_kind: Option<NewKind>,
    error: Signal<Option<String>>,
    onsubmit: EventHandler<(PlaylistName, NewKind)>,
    oncancel: EventHandler,
) -> Element {
    let mut name = use_signal(|| initial.clone());
    let mut kind = use_signal(|| {
        initial_kind.filter(|initial| kinds.contains(initial))
            .or_else(|| kinds.first().copied())
            .unwrap_or(NewKind::Playlist(PlaylistKind::List))
    });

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
                if !kinds.is_empty() {
                    div { class: "popup-choice",
                        for &each in kinds {
                            label { key: "{each.label()}",
                                input {
                                    r#type: "radio",
                                    name: "kind",
                                    checked: kind() == each,
                                    onchange: move |_| kind.set(each),
                                }
                                {each.label()}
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

/// Creates an empty playlist, or a query with an example, then opens its page, starting with `kind`
/// chosen if given. `onclose` is called when it is cancelled or created.
#[component]
fn NewPlaylistPopup(kind: Option<NewKind>, onclose: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let changes = use_context::<PlaylistChanges>();
    let mut error = use_signal(|| None::<String>);

    rsx! {
        NamePopup {
            title: "New Playlist or Query",
            confirm: "Create",
            initial: String::new(),
            kinds: &NewKind::ALL,
            initial_kind: kind,
            error,
            oncancel: onclose,
            onsubmit: move |(name, kind): (PlaylistName, NewKind)| {
                let library = library.clone();
                spawn(async move {
                    let created = library.query(move |library| match kind {
                        NewKind::Playlist(kind) => kind.create(name, library).map(SavedFile::Playlist),
                        NewKind::Query => QueryFile::create(&name, library.data_dir()).map(SavedFile::Query),
                    }).await;
                    match created {
                        Ok(file) => {
                            changes.changed();
                            onclose.call(());
                            navigator.open(file.view());
                        },
                        Err(refused) => error.set(Some(refused.to_string())),
                    }
                });
            },
        }
    }
}

/// Renames a playlist or query. That moves its file, so the page is replaced by the new file's.
/// `onrenamed` is called first, to read it again in case its file is the same.
#[component]
pub(super) fn RenamePopup(
    file: SavedFile,
    name: String,
    onclose: EventHandler,
    onrenamed: EventHandler,
) -> Element {
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let mut error = use_signal(|| None::<String>);

    rsx! {
        NamePopup {
            title: format!("Rename {}", file.noun()),
            confirm: "Rename",
            initial: name,
            error,
            oncancel: onclose,
            onsubmit: move |(name, _)| {
                let (library, file, old) = (library.clone(), file.clone(), file.clone());
                spawn(async move {
                    match library.query(move |library| file.rename(name, library)).await {
                        Ok(renamed) => {
                            // Before it is read again, so that it reads the new file.
                            if let (SavedFile::Playlist(old), SavedFile::Playlist(renamed)) = (&old, &renamed) {
                                sidebar_playlist.renamed(old, renamed.clone());
                            }
                            onrenamed.call(());
                            onclose.call(());
                            navigator.replace(renamed.view());
                        },
                        Err(refused) => error.set(Some(refused.to_string())),
                    }
                });
            },
        }
    }
}

/// Deletes a playlist or query and its image permanently, once confirmed. If its page is open, it
/// goes back.
#[component]
pub(super) fn DeletePopup(file: SavedFile, name: String, onclose: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let changes = use_context::<PlaylistChanges>();
    let sidebar_playlist = use_context::<SidebarPlaylist>();
    let mut error = use_signal(|| None::<String>);
    let title = format!("Delete {}", file.noun());

    rsx! {
        Popup { title, oncancel: onclose,
            form {
                class: "popup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    let (library, file) = (library.clone(), file.clone());
                    spawn(async move {
                        let page = file.view();
                        let is_open = match &file {
                            SavedFile::Playlist(file) => sidebar_playlist.opened().is_some_and(|opened| opened.file == *file),
                            SavedFile::Query(_) => false,
                        };
                        match library.query(move |library| file.delete(library)).await {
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

/// A playlist's or query's kind, as a menu that chooses which kind of playlist to convert it to.
/// `onchange` is given the one chosen. Nothing can become a query, so only a query's menu has it.
#[component]
pub(super) fn KindChoice(kind: NewKind, onchange: EventHandler<PlaylistKind>) -> Element {
    let kinds: &[NewKind] = match kind {
        NewKind::Playlist(_) => &NewKind::PLAYLISTS,
        NewKind::Query => &NewKind::ALL,
    };

    rsx! {
        select {
            class: "playlist-kind",
            title: "Convert to a List or Set",
            onchange: move |event| {
                let chosen = event.value();
                if let Some(kind) = PlaylistKind::ALL.into_iter().find(|&kind| kind_label(kind) == chosen) {
                    onchange.call(kind);
                }
            },
            for &each in kinds {
                option {
                    key: "{each.label()}",
                    value: each.label(),
                    selected: each == kind,
                    {each.label()}
                }
            }
        }
    }
}

/// Confirms replacing a query with a List or Set of its tracks, which loses its SQL.
#[component]
pub(super) fn ConvertQueryPopup(
    name: String,
    kind: PlaylistKind,
    onconfirm: EventHandler,
    oncancel: EventHandler,
) -> Element {
    let order = match kind {
        PlaylistKind::List => "in their current order",
        PlaylistKind::Set => "sorted in library order, without repeats",
    };

    rsx! {
        Popup { title: "Convert to {kind_label(kind)}", oncancel,
            form {
                class: "popup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    onconfirm.call(());
                },
                p {
                    "{name} will become a {kind_label(kind)} of its current tracks, {order}, and won't "
                    "update by itself any more. Its SQL will be deleted. This can't be undone."
                }
                PopupButtons { confirm: "Convert", oncancel }
            }
        }
    }
}

/// Confirms making a List a Set, which loses its order and repeats.
#[component]
pub(super) fn ConvertToSetPopup(name: String, onconfirm: EventHandler, oncancel: EventHandler) -> Element {
    rsx! {
        Popup { title: "Convert to Set", oncancel,
            form {
                class: "popup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    onconfirm.call(());
                },
                p { "{name} will be sorted in library order, and repeated tracks will be removed. This can't be undone." }
                PopupButtons { confirm: "Convert", oncancel }
            }
        }
    }
}

/// A playlist's or query's image, which picks a new one with the system's file picker when
/// selected, and a button to remove it. `onchange` is called once it has changed.
#[component]
pub(super) fn ImagePicker(file: SavedFile, image: Option<Image>, onchange: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let notices = use_context::<NoticeList>();
    // A generated image can't be removed, only replaced.
    let has_image = image.as_ref().is_some_and(Image::is_chosen);

    rsx! {
        div { class: "image-picker",
            ImageChoice {
                image,
                onpicked: {
                    let (library, file) = (library.clone(), file.clone());
                    move |source: PathBuf| {
                        let file = file.clone();
                        change_image(library.clone(), notices, onchange, move |library| {
                            file.set_image(library.data_dir(), &source).map(drop)
                        });
                    }
                },
            }
            if has_image {
                button {
                    class: "remove-image",
                    title: "Remove Image",
                    onclick: {
                        let (library, file) = (library.clone(), file.clone());
                        move |_| {
                            let file = file.clone();
                            change_image(library.clone(), notices, onchange, move |library| {
                                file.remove_image(library)
                            });
                        }
                    },
                    ThemeIcon { icon: Icon::Close }
                }
            }
        }
    }
}

/// An image, which picks another with the webview's picker when selected.
#[cfg(desktop)]
#[component]
fn ImageChoice(image: Option<Image>, onpicked: EventHandler<PathBuf>) -> Element {
    rsx! {
        label { title: "Choose Image",
            input {
                r#type: "file",
                accept: ".jpg,.jpeg,.png,.webp,.svg",
                onchange: move |event: FormEvent| {
                    if let Some(picked) = event.files().first() {
                        onpicked.call(picked.path());
                    }
                },
            }
            PlaylistImage { image, class: "album-cover" }
        }
    }
}

/// An image, which picks another with the system's picker when selected, as the webview's gives no
/// path.
#[cfg(not(desktop))]
#[component]
fn ImageChoice(image: Option<Image>, onpicked: EventHandler<PathBuf>) -> Element {
    rsx! {
        // A label, as on desktops, so that it's styled the same.
        label {
            title: "Choose Image",
            onclick: move |_| {
                spawn(async move {
                    if let Some(picked) = SystemPickers::pick_image().await {
                        onpicked.call(picked);
                    }
                });
            },
            PlaylistImage { image, class: "album-cover" }
        }
    }
}

/// Changes a playlist's or query's image in the background, then calls `onchange`, or says why it
/// couldn't.
fn change_image(
    library: SharedLibrary,
    mut notices: NoticeList,
    onchange: EventHandler,
    change: impl FnOnce(&mut Library) -> Result<(), PlaylistError> + Send + 'static,
) {
    spawn(async move {
        match library.query(change).await {
            Ok(()) => onchange.call(()),
            Err(error) => notices.error(format!("can't change the image: {error}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{NewKind, PlaylistFilter};
    use crate::{app_data::Settings, fixture::Fixture, playlist::PlaylistKind};

    #[test]
    fn filters_create_the_kind_that_they_show() {
        let kinds = PlaylistFilter::ALL.map(PlaylistFilter::new_kind);
        assert_eq!(kinds, [
            None,
            Some(NewKind::Playlist(PlaylistKind::List)),
            Some(NewKind::Playlist(PlaylistKind::Set)),
            Some(NewKind::Query),
        ]);
        assert!(kinds.into_iter().flatten().all(|kind| NewKind::ALL.contains(&kind)));
    }

    fn load(saved: Option<&str>) -> PlaylistFilter {
        let fixture = Fixture::new();
        let mut settings = Settings::open_library(fixture.open().data_dir()).unwrap();
        if let Some(saved) = saved {
            settings.set(PlaylistFilter::SETTING, saved).unwrap();
        }
        PlaylistFilter::load(&mut settings)
    }

    #[test]
    fn restores_the_last_filter_or_every_playlist() {
        for filter in PlaylistFilter::ALL {
            assert_eq!(load(Some(filter.name())), filter);
        }
        assert_eq!(load(None), PlaylistFilter::All);
        assert_eq!(load(Some("Sets")), PlaylistFilter::All);
    }
}
