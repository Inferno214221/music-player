//! The Playlists tab, with Lists and Sets together, and a page for each playlist.

use std::{fs, io, path::{Path, PathBuf}, sync::Arc, time::UNIX_EPOCH};

use dioxus::prelude::*;

use super::{
    artwork::{ArtworkImage, Source},
    enqueue::Enqueuer,
    format_time,
    item_menu::ItemMenu,
    library::{SharedLibrary, loaded, use_query},
    navigation::{Navigator, View},
    notices::NoticeList,
    pages::{BackButton, EnqueueButtons, track_number},
    popup::{Popup, PopupButtons, PopupError},
};
use crate::{
    library::Library,
    playlist::{Listed, PlaylistError, PlaylistFile, PlaylistKind, PlaylistName, UnknownType},
    queue::{Enqueue, Play, Resolved, Warning},
    storage,
};

/// Which kinds of playlist the tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PlaylistFilter {
    #[default]
    All,
    Lists,
    Sets,
}

impl PlaylistFilter {
    /// Every filter, in the order shown.
    const ALL: [PlaylistFilter; 3] = [PlaylistFilter::All, PlaylistFilter::Lists, PlaylistFilter::Sets];

    fn label(self) -> &'static str {
        match self {
            PlaylistFilter::All => "All",
            PlaylistFilter::Lists => "Lists",
            PlaylistFilter::Sets => "Sets",
        }
    }

    fn shows(self, kind: PlaylistKind) -> bool {
        match self {
            PlaylistFilter::All => true,
            PlaylistFilter::Lists => kind == PlaylistKind::List,
            PlaylistFilter::Sets => kind == PlaylistKind::Set,
        }
    }

    /// Shown when there aren't any playlists that the filter shows.
    fn empty(self) -> &'static str {
        match self {
            PlaylistFilter::All => "There are no playlists yet.",
            PlaylistFilter::Lists => "There are no Lists yet.",
            PlaylistFilter::Sets => "There are no Sets yet.",
        }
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
    let PlaylistsTab { filter, mut creating } = use_context();
    let changes = use_context::<PlaylistChanges>();
    let playlists = use_query(move || {
        changes.track();
        |library: &mut Library| -> io::Result<_> {
            let data_dir = library.data_dir();
            let listed = PlaylistFile::all(data_dir)?.into_iter()
                .map(|listed| (Image::read(&listed.file, data_dir), listed))
                .collect::<Vec<_>>();
            Ok(listed)
        }
    });

    rsx! {
        div { class: "page",
            if creating() {
                NewPlaylistPopup { onclose: move |_| creating.set(false) }
            }
            {loaded(&playlists.read(), |playlists: &Vec<(Option<Image>, Listed)>| {
                let filter = filter();
                let shown: Vec<_> = playlists.iter()
                    .filter(|(_, listed)| filter.shows(listed.kind))
                    .collect();
                rsx! {
                    if shown.is_empty() {
                        div { class: "status", {filter.empty()} }
                    }
                    div { class: "grid",
                        for (image, Listed { file, name, kind }) in shown {
                            button {
                                key: "{file}",
                                class: "tile",
                                onclick: {
                                    let view = View::Playlist(file.clone());
                                    move |_| navigator.open(view.clone())
                                },
                                oncontextmenu: item_menu.opener(Enqueue::playlist(*kind, file.clone(), name.clone())),
                                PlaylistImage { image: image.clone(), class: "tile-image" }
                                div { class: "tile-title", "{name}" }
                                div { class: "tile-detail", {kind_label(*kind)} }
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
    tracks: Vec<Arc<Play>>,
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
    };
    let mut popup = use_signal(|| None::<PagePopup>);
    // Read again whenever a playlist changes, such as this one's image.
    let changes = use_context::<PlaylistChanges>();
    let details = use_query({
        let file = file.clone();
        move || {
            changes.track();
            let file = file.clone();
            move |library: &mut Library| -> Result<_, storage::Error> {
                let (playlist, unknown_type) = file.read(library)?;
                let Resolved { tracks, warnings } = playlist.resolve(library)?;
                let missing = warnings.iter()
                    .filter(|warning| matches!(warning, Warning::Missing(_)))
                    .count();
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
                                div { class: "detail", {format!("{kind_label} ({})", count(tracks.len(), "track"))} }
                            }
                            div { class: "album-actions",
                                div { class: "play-buttons",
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
                            div { class: "status", {missing_text(*missing)} }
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
                let (library, file) = (library.clone(), file.clone());
                spawn(async move {
                    match library.query(move |library| file.rename(name, library)).await {
                        Ok(renamed) => {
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
                        match library.query(move |library| file.delete(library.data_dir())).await {
                            Ok(()) => {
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

/// What a playlist's rows and headings need to open pages and menus, and to queue tracks. Cheap to
/// copy.
#[derive(Clone, Copy)]
struct Rows {
    navigator: Navigator,
    enqueuer: Enqueuer,
    item_menu: ItemMenu,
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

    fn list(self, tracks: &[Arc<Play>]) -> Element {
        list_tracks(tracks, self)
    }

    fn set(self, tracks: &[Arc<Play>]) -> Element {
        set_tracks(tracks, self)
    }
}

/// A List's tracks, in order, with their covers, album artists and albums in columns, as in the
/// History tab. A track's own artist follows its title if it differs from the album artist. Each is
/// added to the queue alone when selected.
fn list_tracks(tracks: &[Arc<Play>], rows: Rows) -> Element {
    rsx! {
        ol { class: "tracks",
            for (index, track) in tracks.iter().enumerate() {
                li { key: "{index}",
                    button {
                        class: "track list-track",
                        title: "Add to the queue",
                        onclick: rows.enqueue(track),
                        oncontextmenu: rows.item_menu.opener(Enqueue::Track(track.path().clone())),
                        span { class: "number", "{index + 1}" }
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
                    }
                }
            }
        }
    }
}

/// A Set's tracks, which are in library order, grouped by album artist and then by album, each
/// beside its image and name. Each track is added to the queue alone when selected.
fn set_tracks(tracks: &[Arc<Play>], rows: Rows) -> Element {
    rsx! {
        div { class: "set-groups",
            for group in tracks.chunk_by(|a, b| a.artist_dir() == b.artist_dir()) {
                {artist_group(group, rows)}
            }
        }
    }
}

/// An album artist's tracks in a Set, grouped by album. Never empty.
fn artist_group(group: &[Arc<Play>], rows: Rows) -> Element {
    let artist = group[0].artist();

    rsx! {
        div { key: "{artist.dir()}", class: "set-group",
            div {
                class: "set-heading",
                oncontextmenu: rows.item_menu.opener(Enqueue::Artist(artist.dir().clone())),
                ArtworkImage {
                    path: artist.mug().map(|mug| mug.to_path_buf()),
                    class: "set-image",
                }
                button {
                    class: "link",
                    onclick: rows.open(View::Artist(artist.dir().clone())),
                    "{artist.name()}"
                }
            }
            div { class: "set-albums",
                for album_tracks in group.chunk_by(|a, b| a.album_dir() == b.album_dir()) {
                    {album_group(album_tracks, rows)}
                }
            }
        }
    }
}

/// An album's tracks in a Set. Never empty.
fn album_group(group: &[Arc<Play>], rows: Rows) -> Element {
    let first = &group[0];
    let (album, artist) = (first.album(), first.artist());
    // Disc numbers are only shown if there is more than one disc.
    let discs = group.iter().any(|track| track.disc_number().is_some_and(|disc| disc > 1));

    rsx! {
        div { key: "{album.dir()}", class: "set-group",
            div {
                class: "set-heading",
                oncontextmenu: rows.item_menu.opener(Enqueue::Album(album.dir().clone())),
                ArtworkImage {
                    path: album.cover().map(|cover| cover.to_path_buf()),
                    class: "set-image",
                }
                button {
                    class: "link",
                    onclick: rows.open(View::Album(album.dir().clone())),
                    "{album.title()}"
                }
            }
            ol { class: "tracks set-tracks",
                for track in group {
                    li { key: "{track.path()}",
                        button {
                            class: "track",
                            title: "Add to the queue",
                            onclick: rows.enqueue(track),
                            oncontextmenu: rows.item_menu.opener(Enqueue::Track(track.path().clone())),
                            span { class: "number", {track_number(track, discs)} }
                            span { class: "track-title",
                                "{track.title()}"
                                if *track.artist_text() != *artist.name() {
                                    span { class: "detail", " - {track.artist_text()}" }
                                }
                            }
                            span { class: "time", {format_time(*track.duration())} }
                        }
                    }
                }
            }
        }
    }
}
