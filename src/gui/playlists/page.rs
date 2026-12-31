//! A playlist's page: a List's tracks in order, or a Set's grouped by artist and album.

use std::sync::Arc;

use dioxus::prelude::*;

use super::{ConvertToSetPopup, DeletePopup, EntryChange, Image, ImagePicker, KindChoice, NewKind, PlaylistChanges, PlaylistEditor, RenamePopup, SavedFile, kind_label};
use crate::gui::{
    TrackSummary,
    components::{
        artwork::ArtworkImage,
        icons::{Icon, IconAction, ThemeIcon},
        item_menu::{ItemMenu, Remove},
        notices::NoticeList,
    },
    enqueue::Enqueuer,
    format_time,
    library::{LibraryDrag, SharedLibrary, loaded, use_query},
    navigation::{Navigator, Page, View},
    pages::artist_album::{BackButton, EnqueueButtons, several_discs, track_number},
    sidebar_playlist::SidebarPlaylist,
};
use crate::{
    library::Library,
    playlist::{EntryRef, PlaylistFile, PlaylistKind, PlaylistName, Removal, UnknownType},
    queue::{Enqueue, Play},
    storage,
};

/// Says how many entries of a playlist are hidden, because they aren't in the library.
fn missing_text(missing: usize) -> String {
    match missing {
        1 => "1 track isn't shown, because it isn't in the library.".to_owned(),
        _ => format!("{missing} tracks aren't shown, because they aren't in the library."),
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

/// A List's tracks in order, or a Set's grouped by album. Its name, kind and image can be changed,
/// and it can be deleted.
#[component]
pub(crate) fn PlaylistPage(file: PlaylistFile) -> Element {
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
                    image: Image::read(&SavedFile::Playlist(file.clone()), library.data_dir()),
                    tracks,
                    missing,
                    unknown_type,
                })
            }
        }
    });

    // The kind chosen from the menu, until the playlist is converted to it or that's cancelled. The
    // menu follows it, so that it goes back to the playlist's kind if it isn't converted.
    let mut converting = use_signal(|| None::<PlaylistKind>);
    let library = use_context::<SharedLibrary>();
    let mut notices = use_context::<NoticeList>();
    let convert = use_callback({
        let file = file.clone();
        move |kind: PlaylistKind| {
            let (library, file) = (library.clone(), file.clone());
            spawn(async move {
                if let Err(error) = library.query(move |library| file.convert(kind, library)).await {
                    notices.error(format!("can't convert the playlist: {error}"));
                }
                changes.changed();
                converting.set(None);
            });
        }
    });

    rsx! {
        Page {
            {loaded(&details.read(), |PlaylistDetails { name, kind, image, tracks, missing, unknown_type }| {
                let item = Enqueue::playlist(*kind, file.clone(), name.clone());
                let open_menu = rows.item_menu.opener(item.clone());
                let kind_label = kind_label(*kind);
                let summary = TrackSummary::of(tracks.iter().map(|(_, track)| *track.duration()));
                rsx! {
                    match popup() {
                        Some(PagePopup::Rename) => rsx! {
                            RenamePopup {
                                file: SavedFile::Playlist(file.clone()),
                                name: name.to_string(),
                                onclose: move |_| popup.set(None),
                                onrenamed: move |_| changes.changed(),
                            }
                        },
                        Some(PagePopup::Delete) => rsx! {
                            DeletePopup {
                                file: SavedFile::Playlist(file.clone()),
                                name: name.to_string(),
                                onclose: move |_| popup.set(None),
                            }
                        },
                        None => rsx! {},
                    }
                    if converting() == Some(PlaylistKind::Set) {
                        ConvertToSetPopup {
                            name: name.to_string(),
                            onconfirm: move |_| convert(PlaylistKind::Set),
                            oncancel: move |_| converting.set(None),
                        }
                    }
                    // Its background, image, name and buttons open the playlist's menu, as on an
                    // album's page. Tracks and Set headings open their own.
                    div {
                        class: "album-page",
                        oncontextmenu: open_menu,
                        BackButton {}
                        div { class: "album-header",
                            ImagePicker {
                                file: SavedFile::Playlist(file.clone()),
                                image: image.clone(),
                                onchange: move |_| changes.changed(),
                            }
                            div { class: "album-info",
                                h1 { "{name}" }
                                KindChoice {
                                    kind: NewKind::Playlist(converting().unwrap_or(*kind)),
                                    onchange: move |chosen| {
                                        converting.set(Some(chosen));
                                        // Nothing is lost by making a List, so only a Set is confirmed.
                                        if chosen == PlaylistKind::List {
                                            convert(chosen);
                                        }
                                    },
                                }
                                div { class: "detail", "{summary}" }
                                div { class: "album-actions",
                                    EnqueueButtons { item }
                                    IconAction {
                                        icon: Icon::EditInSidebar,
                                        name: "Edit in Sidebar",
                                        description: Some(if is_open { "already open in the sidebar" } else { "edit it in place of the queue" }),
                                        disabled: is_open,
                                        onclick: {
                                            let file = file.clone();
                                            move |_| sidebar_playlist.open(file.clone())
                                        },
                                    }
                                    IconAction {
                                        icon: Icon::Rename,
                                        name: "Rename",
                                        onclick: move |_| popup.set(Some(PagePopup::Rename)),
                                    }
                                    IconAction {
                                        icon: Icon::Delete,
                                        name: "Delete",
                                        onclick: move |_| popup.set(Some(PagePopup::Delete)),
                                    }
                                }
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
                                    "Remove Missing Tracks"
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
                ThemeIcon { icon: Icon::Close }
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
        ol { class: "tracks list-tracks",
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
                        {rows.remove_button(Removal::Entry(entry.clone()), "Remove from Playlist")}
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
        div { key: "{artist.dir()}", class: "set-group artist-group",
            div {
                class: "set-heading",
                oncontextmenu: rows.menu(Enqueue::Artist(artist.dir().clone()), removal.clone()),
                draggable: LibraryDrag::DRAGGABLE,
                ondragstart: rows.library_drag.starter(Enqueue::Artist(artist.dir().clone())),
                ondragend: rows.library_drag.ender(),
                // Their stylised name, as on their page, or their name without one, with the button
                // that removes them over its corner.
                div { class: "artist-heading",
                    button {
                        class: "link artist-name",
                        title: "{artist.name()}",
                        onclick: rows.open(View::Artist(artist.dir().clone())),
                        ArtworkImage {
                            path: artist.stylised_name().map(|name| name.to_path_buf()),
                            class: "set-stylised-name",
                            sized_by_image: true,
                            fallback: rsx! { "{artist.name()}" },
                        }
                    }
                    {rows.remove_button(removal.clone(), "Remove the artist's tracks from the playlist")}
                }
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
                draggable: LibraryDrag::DRAGGABLE,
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
                            draggable: LibraryDrag::DRAGGABLE,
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
                            {rows.remove_button(Removal::Entry(entry.clone()), "Remove from Playlist")}
                        }
                    }
                }
            }
        }
    }
}
