//! A query's page, which runs it and shows its results, with an editor for its SQL.

use std::sync::Arc;

use diesel::OptionalExtension;
use dioxus::{core::spawn_forever, prelude::*};

use super::{ConvertQueryPopup, DeletePopup, Image, ImagePicker, KindChoice, NewKind, PlaylistChanges, RenamePopup, SavedFile};
use crate::gui::{
    TrackSummary,
    WindowFocus,
    components::{
        artwork::ArtworkImage,
        icons::{Icon, IconAction},
        item_menu::ItemMenu,
        notices::{NoticeList, sentence_case},
    },
    format_time,
    library::{LibraryDrag, SharedLibrary, loaded, use_query},
    navigation::{Navigator, Page, View},
    pages::{artist_album::{BackButton, EnqueueButtons}, grids::{AlbumTile, ArtistTile}},
    sidebar::enqueue::Enqueuer,
};
use crate::{
    library::Library,
    model::{Album, Artist},
    platform::{Files, SystemFiles},
    playlist::PlaylistKind,
    query::{QueryFile, Rows},
    queue::{Enqueue, Play},
    storage,
};

/// A query's results, as they are shown.
#[derive(Debug)]
enum Shown {
    Empty,
    Tracks(Vec<Arc<Play>>),
    Albums(Vec<(Album, Artist)>),
    Artists(Vec<Artist>),
}

/// What running a query found.
#[derive(Debug)]
struct Results {
    shown: Shown,
    /// The tracks that queueing it would yield.
    summary: TrackSummary,
    /// Rows that aren't in the library, which aren't shown.
    missing: usize,
}

impl Results {
    /// Runs the query's SQL, which was read from its file, then reads what its rows are.
    fn read(file: &QueryFile, sql: &str, library: &mut Library) -> Result<Self, storage::Error> {
        let rows = file.run_sql(sql, library)?;
        let resolved = rows.resolve(library)?;
        let summary = TrackSummary::of(resolved.tracks.iter().map(|track| *track.duration()));
        // Each row that isn't in the library has a warning.
        let missing = resolved.warnings.len();
        let shown = match rows {
            Rows::Empty => Shown::Empty,
            Rows::Tracks(_) => Shown::Tracks(resolved.tracks),
            Rows::Albums(dirs) => {
                let mut albums = Vec::new();
                for dir in dirs {
                    if let Some(album) = library.album(&dir).optional()? {
                        let artist = library.artist(album.artist_dir())?;
                        albums.push((album, artist));
                    }
                }
                Shown::Albums(albums)
            },
            Rows::Artists(dirs) => {
                let mut artists = Vec::new();
                for dir in dirs {
                    artists.extend(library.artist(&dir).optional()?);
                }
                Shown::Artists(artists)
            },
        };
        Ok(Results { shown, summary, missing })
    }
}

/// Says how many rows are hidden, because they aren't in the library.
fn missing_text(missing: usize) -> String {
    match missing {
        1 => "1 row isn't shown, because it isn't in the library.".to_owned(),
        _ => format!("{missing} rows aren't shown, because they aren't in the library."),
    }
}

/// A popup that a query's page can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PagePopup {
    Rename,
    Delete,
}

/// What a query's page shows.
struct QueryDetails {
    image: Option<Image>,
    /// The query's SQL, or why it couldn't be read.
    sql: Result<String, String>,
    /// Its results, or why it couldn't be run.
    results: Result<Results, String>,
}

impl QueryDetails {
    /// Reads the query's file, then runs it. Its own errors are shown on the page, rather than in
    /// place of it.
    fn read(file: &QueryFile, library: &mut Library) -> Self {
        let image = Image::read(&SavedFile::Query(file.clone()), library.data_dir());
        let sql = file.read(library.data_dir()).map_err(|error| error.to_string());
        let results = match &sql {
            Ok(sql) => Results::read(file, sql, library).map_err(|error| error.to_string()),
            Err(error) => Err(error.clone()),
        };
        QueryDetails { image, sql, results }
    }
}

/// A query, laid out like a playlist's page, with an editor for its SQL, and its results, or why
/// it couldn't be run in their place. It runs whenever the page opens, it is saved or reloaded, or
/// the window regains focus, in case it was edited elsewhere. Its name and image can be changed,
/// and it can be deleted, or converted to a List or Set, whose page replaces it.
#[component]
pub(crate) fn QueryPage(file: QueryFile) -> Element {
    let item_menu = use_context::<ItemMenu>();
    let changes = use_context::<PlaylistChanges>();
    let focus = use_context::<WindowFocus>();
    let mut popup = use_signal(|| None::<PagePopup>);
    // Increases whenever the query is saved or reloaded.
    let mut reloads = use_signal(|| 0_u64);
    let saved = SavedFile::Query(file.clone());
    let page = use_query({
        let file = file.clone();
        move || {
            changes.track();
            focus.track();
            reloads.read();
            let file = file.clone();
            move |library: &mut Library| -> Result<_, storage::Error> {
                Ok(QueryDetails::read(&file, library))
            }
        }
    });
    let item = Enqueue::Query(file.clone());

    // The kind chosen from the menu, until the query is converted to it or that's cancelled. The
    // menu follows it, so that it goes back to Query if it isn't converted.
    let mut converting = use_signal(|| None::<PlaylistKind>);
    let library = use_context::<SharedLibrary>();
    let navigator = use_context::<Navigator>();
    let mut notices = use_context::<NoticeList>();
    let convert = use_callback({
        let file = file.clone();
        move |kind: PlaylistKind| {
            let (library, file) = (library.clone(), file.clone());
            spawn(async move {
                match library.query(move |library| file.convert(kind, library)).await {
                    Ok(playlist) => {
                        // Left first, so that the page isn't read again without its file.
                        navigator.replace(View::Playlist(playlist));
                        changes.changed();
                    },
                    Err(error) => {
                        notices.error(format!("can't convert the query: {error}"));
                        converting.set(None);
                    },
                }
            });
        }
    });

    rsx! {
        Page {
            {loaded(&page.read(), |QueryDetails { image, sql, results }| rsx! {
                match popup() {
                    Some(PagePopup::Rename) => rsx! {
                        RenamePopup {
                            file: saved.clone(),
                            name: file.to_string(),
                            onclose: move |_| popup.set(None),
                            onrenamed: move |_| changes.changed(),
                        }
                    },
                    Some(PagePopup::Delete) => rsx! {
                        DeletePopup { file: saved.clone(), name: file.to_string(), onclose: move |_| popup.set(None) }
                    },
                    None => rsx! {},
                }
                if let Some(kind) = converting() {
                    ConvertQueryPopup {
                        name: file.to_string(),
                        kind,
                        onconfirm: move |_| convert(kind),
                        oncancel: move |_| converting.set(None),
                    }
                }
                // Its background, image, name and buttons open the query's menu. Results open
                // their own.
                div {
                    class: "album-page",
                    oncontextmenu: item_menu.opener(item.clone()),
                    BackButton {}
                    div { class: "album-header",
                        ImagePicker {
                            file: saved.clone(),
                            image: image.clone(),
                            onchange: move |_| changes.changed(),
                        }
                        div { class: "album-info",
                            h1 { "{file}" }
                            KindChoice {
                                kind: converting().map_or(NewKind::Query, NewKind::Playlist),
                                onchange: move |chosen| converting.set(Some(chosen)),
                            }
                            if let Ok(results) = results {
                                div { class: "detail", "{results.summary}" }
                            }
                            div { class: "album-actions",
                                EnqueueButtons { item: item.clone() }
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
                    if let Ok(sql) = sql {
                        QueryEditor { file: file.clone(), saved: sql.clone(), onreload: move |_| reloads += 1 }
                    }
                    match results {
                        Err(error) => rsx! { div { class: "status", {sentence_case(error)} } },
                        Ok(results) => rsx! {
                            if results.missing > 0 {
                                div { class: "status", {missing_text(results.missing)} }
                            }
                            {shown(&results.shown)}
                        },
                    }
                }
            })}
        }
    }
}

/// The query's SQL, which can be changed then saved, or reverted to `saved`. Saving or reloading
/// calls `onreload`, to read and run it again. Changes that haven't been saved are kept when it is
/// reloaded.
#[component]
fn QueryEditor(file: QueryFile, saved: String, onreload: EventHandler) -> Element {
    let library = use_context::<SharedLibrary>();
    let mut notices = use_context::<NoticeList>();
    // What has been typed since it was last saved or reverted.
    let mut draft = use_signal(|| None::<String>);
    let changed = draft.read().as_ref().is_some_and(|draft| *draft != saved);
    let text = draft.read().clone().unwrap_or_else(|| saved.clone());
    // Only desktops have an editor to open it in, and so a way for it to change elsewhere.
    #[cfg(desktop)]
    let elsewhere = rsx! {
        IconAction {
            icon: Icon::OpenInEditor,
            name: "Open in Editor",
            description: "open the file in the default application for it",
            onclick: {
                let (library, file) = (library.clone(), file.clone());
                move |_| open_in_editor(library.clone(), notices, file.clone())
            },
        }
        IconAction {
            icon: Icon::Reload,
            name: "Reload",
            description: "read and run it again, in case it was changed elsewhere",
            onclick: move |_| onreload.call(()),
        }
    };
    #[cfg(not(desktop))]
    let elsewhere = rsx! {};

    rsx! {
        div { class: "query-editor",
            // Its own menu would be the query's, which doesn't help while editing.
            oncontextmenu: |event| event.stop_propagation(),
            textarea {
                spellcheck: "false",
                value: text,
                oninput: move |event| draft.set(Some(event.value())),
            }
            div { class: "query-editor-buttons",
                IconAction {
                    icon: Icon::Save,
                    name: "Save",
                    description: "save the SQL, then run it",
                    disabled: !changed,
                    onclick: {
                        let (library, file) = (library.clone(), file.clone());
                        move |_| {
                            let Some(sql) = draft() else { return };
                            let (library, file) = (library.clone(), file.clone());
                            spawn(async move {
                                match library.query(move |library| file.write(library.data_dir(), &sql)).await {
                                    Ok(()) => {
                                        draft.set(None);
                                        onreload.call(());
                                    },
                                    Err(error) => notices.error(format!("can't save the query: {error}")),
                                }
                            });
                        }
                    },
                }
                IconAction {
                    icon: Icon::Revert,
                    name: "Revert",
                    description: "undo the changes since it was saved",
                    disabled: !changed,
                    onclick: move |_| draft.set(None),
                }
                {elsewhere}
            }
        }
    }
}

/// Opens a query's file in the system's default application for it, or says why it couldn't. This
/// continues even if what asked, such as the menu, closes.
pub(crate) fn open_in_editor(library: SharedLibrary, mut notices: NoticeList, file: QueryFile) {
    spawn_forever(async move {
        let opened = library.query(move |library| SystemFiles::open(&file.path(library.data_dir()))).await;
        if let Err(error) = opened {
            notices.error(format!("can't open the query: {error}"));
        }
    });
}

/// Tracks in the columns of a List's page, and albums and artists in grids.
fn shown(shown: &Shown) -> Element {
    match shown {
        Shown::Empty => rsx! { div { class: "status", "This query has no results." } },
        Shown::Tracks(tracks) => rsx! { QueryTracks { tracks: tracks.clone() } },
        // Rows can repeat, so they are keyed by their place.
        Shown::Albums(albums) => rsx! {
            div { class: "grid",
                for (index, (album, artist)) in albums.iter().enumerate() {
                    AlbumTile { key: "{index}", album: album.clone(), detail: artist.name().clone() }
                }
            }
        },
        Shown::Artists(artists) => rsx! {
            div { class: "grid",
                for (index, artist) in artists.iter().enumerate() {
                    ArtistTile { key: "{index}", artist: artist.clone() }
                }
            }
        },
    }
}

/// A query's tracks, in its order, laid out as a List's are, but without changing them. Each is
/// added to the queue alone when selected.
#[component]
fn QueryTracks(tracks: Vec<Arc<Play>>) -> Element {
    let navigator = use_context::<Navigator>();
    let enqueuer = use_context::<Enqueuer>();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let add_title = enqueuer.add_title();
    // Opens a page from within a row, without also selecting the row.
    let open = move |view: View| move |event: MouseEvent| {
        event.stop_propagation();
        navigator.open(view.clone());
    };

    rsx! {
        ol { class: "tracks list-tracks",
            for (row, track) in tracks.iter().enumerate() {
                li { key: "{row}",
                    div {
                        class: "track list-track",
                        title: add_title.as_str(),
                        onclick: {
                            let item = Enqueue::Track(track.path().clone());
                            move |_| enqueuer.push(item.clone())
                        },
                        oncontextmenu: item_menu.opener(Enqueue::Track(track.path().clone())),
                        draggable: LibraryDrag::DRAGGABLE,
                        ondragstart: library_drag.starter(Enqueue::Track(track.path().clone())),
                        ondragend: library_drag.ender(),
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
                            onclick: open(View::Artist(track.artist().dir().clone())),
                            "{track.artist().name()}"
                        }
                        span {
                            class: "link detail",
                            onclick: open(View::Album(track.album().dir().clone())),
                            "{track.album().title()}"
                        }
                        span { class: "time", {format_time(*track.duration())} }
                    }
                }
            }
        }
    }
}
