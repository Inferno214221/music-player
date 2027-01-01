//! Pages for a single artist or album.

use std::sync::Arc;

use diesel::QueryResult;
use dioxus::prelude::*;

use super::{grids::AlbumTile, sorting::Sorts};
use crate::gui::{
    TrackSummary,
    components::{
        artwork::ArtworkImage,
        icons::{Icon, IconAction, ThemeIcon},
        item_menu::{ItemMenu, Target},
    },
    format_time,
    library::{LibraryDrag, loaded, use_query},
    navigation::{Navigator, Page, View},
    sidebar::enqueue::Enqueuer,
};
use crate::{
    library::Library,
    model::{Album, AlbumDir, AlbumTracklists, Artist, ArtistDir, Track, TracklistPath},
    queue::Enqueue,
};

/// Returns to the previous view. Android has its own Back instead.
#[component]
pub(crate) fn BackButton() -> Element {
    if cfg!(not(desktop)) {
        return rsx! {};
    }
    let navigator = use_context::<Navigator>();
    rsx! {
        button {
            class: "back",
            title: "Back",
            onclick: move |_| navigator.back(),
            ThemeIcon { icon: Icon::Back }
        }
    }
}

/// Adds an item to the end of the queue, or of the playlist open in its place, as it is or
/// shuffled, or to a playlist. Laid out by the page's row of actions, which they start.
#[component]
pub(crate) fn EnqueueButtons(item: Enqueue) -> Element {
    let enqueuer = use_context::<Enqueuer>();
    let item_menu = use_context::<ItemMenu>();
    let shuffled = item.clone().shuffled();
    let target = Target::Item(item.clone());
    rsx! {
        IconAction {
            icon: Icon::Enqueue,
            name: enqueuer.enqueue_label(),
            onclick: move |_| enqueuer.push(item.clone()),
        }
        if let Some(label) = enqueuer.shuffle_label() {
            IconAction {
                icon: Icon::Shuffle,
                name: label,
                onclick: move |_| enqueuer.push(shuffled.clone()),
            }
        }
        IconAction {
            icon: Icon::AddToPlaylist,
            name: "Add to Playlist",
            onclick: move |_| item_menu.add_to_playlist(target.clone()),
        }
    }
}

/// A background, such as the artist's, fading into the page's colour, without a placeholder.
#[component]
pub(crate) fn Backdrop(path: Option<std::path::PathBuf>) -> Element {
    rsx! {
        div { class: "backdrop",
            ArtworkImage {
                path,
                class: "backdrop-image",
                // Shown nearly as wide as the window.
                full_size: true,
                fallback: rsx! { div { class: "backdrop-image missing" } },
            }
            div { class: "fade" }
        }
    }
}

struct ArtistDetails {
    artist: Artist,
    albums: Vec<Album>,
}

/// An artist, with their albums.
#[component]
pub(crate) fn ArtistPage(dir: ArtistDir) -> Element {
    let navigator = use_context::<Navigator>();
    let sorting = use_context::<Sorts>().artist_albums;
    let item_menu = use_context::<ItemMenu>();
    let details = use_query({
        let dir = dir.clone();
        move || {
            let (dir, sorting) = (dir.clone(), sorting());
            move |library: &mut Library| -> QueryResult<_> {
                let artist = library.artist(&dir)?;
                Ok(ArtistDetails { artist, albums: library.sorted_albums_of(&dir, sorting)? })
            }
        }
    });

    rsx! {
        Page { class: "artist-page",
            {loaded(&details.read(), |ArtistDetails { artist, albums }| rsx! {
                // Its background, stylised name and buttons open the artist's menu.
                div {
                    class: "hero",
                    oncontextmenu: item_menu.opener(Enqueue::Artist(dir.clone())),
                    Backdrop { path: artist.background().map(|background| background.to_path_buf()) }
                    BackButton {}
                    // The actions are just to the right of the name.
                    div { class: "hero-foot",
                        button {
                            class: "hero-name",
                            title: "All Artist Tracks",
                            onclick: {
                                let view = View::ArtistSongs(dir.clone());
                                move |_| navigator.open(view.clone())
                            },
                            ArtworkImage {
                                path: artist.icon().map(|name| name.to_path_buf()),
                                class: "stylised-name",
                                sized_by_image: true,
                                fallback: rsx! { h1 { "{artist.name()}" } },
                            }
                        }
                        div { class: "hero-actions",
                            EnqueueButtons { item: Enqueue::Artist(dir.clone()) }
                        }
                    }
                }
                div { class: "grid",
                    for album in albums {
                        AlbumTile {
                            key: "{album.dir()}",
                            album: album.clone(),
                            detail: album.original_date()
                                .map(|date| date.year().to_string().into())
                                .unwrap_or_else(|| "".into()),
                        }
                    }
                }
            })}
        }
    }
}

struct ArtistSongs {
    artist: Artist,
    /// Each album with tracks, sorted as the artist page's albums are, with the tracks that
    /// queueing it would yield.
    albums: Vec<(Album, Vec<Track>)>,
}

/// Every track that queueing an artist would yield, grouped by album, beside its cover and title,
/// as on a Set's page.
#[component]
pub(crate) fn ArtistSongsPage(dir: ArtistDir) -> Element {
    let navigator = use_context::<Navigator>();
    let sorting = use_context::<Sorts>().artist_albums;
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let songs = use_query({
        let dir = dir.clone();
        move || {
            let (dir, sorting) = (dir.clone(), sorting());
            move |library: &mut Library| -> QueryResult<_> {
                let artist = library.artist(&dir)?;
                let mut albums = Vec::new();
                for album in library.sorted_albums_of(&dir, sorting)? {
                    let tracks = library.default_tracks(album.dir())?;
                    if !tracks.is_empty() {
                        albums.push((album, tracks));
                    }
                }
                Ok(ArtistSongs { artist, albums })
            }
        }
    });

    rsx! {
        Page {
            {loaded(&songs.read(), |ArtistSongs { artist, albums }| {
                let summary = TrackSummary::of(
                    albums.iter().flat_map(|(_, tracks)| tracks).map(|track| *track.duration()),
                );
                rsx! {
                    // Its background, image, name and buttons open the artist's menu. Albums and
                    // tracks open their own.
                    div {
                        class: "album-page",
                        oncontextmenu: item_menu.opener(Enqueue::Artist(dir.clone())),
                        Backdrop { path: artist.background().map(|background| background.to_path_buf()) }
                        BackButton {}
                        div { class: "album-header",
                            ArtworkImage {
                                path: artist.mug().map(|mug| mug.to_path_buf()),
                                class: "album-cover",
                            }
                            div { class: "album-info",
                                h1 { "{artist.name()}" }
                                div { class: "detail", "{summary}" }
                                div { class: "album-actions",
                                    EnqueueButtons { item: Enqueue::Artist(dir.clone()) }
                                }
                            }
                        }
                        div { class: "set-groups",
                            for (album, tracks) in albums {
                                div { key: "{album.dir()}", class: "set-group",
                                    div {
                                        class: "set-heading",
                                        oncontextmenu: item_menu.opener(Enqueue::Album(album.dir().clone())),
                                        draggable: LibraryDrag::DRAGGABLE,
                                        ondragstart: library_drag.starter(Enqueue::Album(album.dir().clone())),
                                        ondragend: library_drag.ender(),
                                        ArtworkImage {
                                            path: album.cover().map(|cover| cover.to_path_buf()),
                                            class: "set-image",
                                        }
                                        button {
                                            class: "link",
                                            onclick: {
                                                let view = View::Album(album.dir().clone());
                                                move |_| navigator.open(view.clone())
                                            },
                                            "{album.title()}"
                                        }
                                    }
                                    TrackList { tracks: tracks.clone(), album_artist: artist.name().clone(), grouped: true }
                                }
                            }
                        }
                    }
                }
            })}
        }
    }
}

struct AlbumDetails {
    album: Album,
    artist: Artist,
    tracks: Vec<Track>,
    tracklists: AlbumTracklists,
}

/// An album with the tracks of its default tracklist, or of the alternate one whose tab is
/// selected. Without a default, every track is shown. Changing tab isn't added to the navigation
/// history, and the page always opens on the default.
#[component]
pub(crate) fn AlbumPage(dir: AlbumDir) -> Element {
    let navigator = use_context::<Navigator>();
    let item_menu = use_context::<ItemMenu>();
    // The selected alternate tracklist, or `None` for the default.
    let mut selected = use_signal(|| None::<TracklistPath>);
    let details = use_query({
        let dir = dir.clone();
        move || {
            let (dir, tracklist) = (dir.clone(), selected());
            move |library: &mut Library| -> QueryResult<_> {
                let album = library.album(&dir)?;
                let artist = library.artist(album.artist_dir())?;
                // The default tracklist can leave tracks out, such as bonus or hidden tracks.
                let tracks = match (&tracklist, library.default_tracklist(&dir)?) {
                    (Some(tracklist), _) => library.tracklist_tracks(tracklist)?,
                    (None, Some(default)) => library.tracklist_tracks(default.path())?,
                    (None, None) => library.tracks(&dir)?,
                };
                let tracklists = AlbumTracklists::new(library.tracklists(&dir)?);
                Ok(AlbumDetails { album, artist, tracks, tracklists })
            }
        }
    });
    let item = match selected() {
        Some(tracklist) => Enqueue::Tracklist(tracklist),
        None => Enqueue::Album(dir.clone()),
    };

    rsx! {
        Page {
            {loaded(&details.read(), |AlbumDetails { album, artist, tracks, tracklists }| {
                let artist_view = View::Artist(artist.dir().clone());
                rsx! {
                    // Its background, cover, title and buttons open the menu of the album, or of
                    // the selected tracklist. Tracks and tabs open their own.
                    div {
                        class: "album-page",
                        oncontextmenu: item_menu.opener(item.clone()),
                        // The album's own background, else the artist's.
                        Backdrop {
                            path: album.background()
                                .or(artist.background())
                                .map(|background| background.to_path_buf()),
                        }
                        BackButton {}
                        div { class: "album-header",
                            ArtworkImage {
                                path: album.cover().map(|cover| cover.to_path_buf()),
                                class: "album-cover",
                            }
                            div { class: "album-info",
                                h1 { "{album.title()}" }
                                button {
                                    class: "link",
                                    onclick: move |_| navigator.open(artist_view.clone()),
                                    "{artist.name()}"
                                }
                                if let Some(date) = album.original_date() {
                                    div { class: "detail", "{date}" }
                                }
                                div { class: "detail",
                                    {TrackSummary::of(tracks.iter().map(|track| *track.duration())).to_string()}
                                }
                                div { class: "album-actions",
                                    EnqueueButtons { item: item.clone() }
                                }
                            }
                        }
                        if !tracklists.alternates().is_empty() {
                            nav { class: "tracklist-tabs",
                                button {
                                    class: if selected.read().is_none() { "tracklist-tab open" } else { "tracklist-tab" },
                                    onclick: move |_| selected.set(None),
                                    oncontextmenu: item_menu.opener(Enqueue::Album(dir.clone())),
                                    {tracklists.default_name().map_or("Album", |name| name.as_ref())}
                                }
                                for alternate in tracklists.alternates() {
                                    button {
                                        key: "{alternate.path()}",
                                        class: if selected.read().as_ref() == Some(alternate.path()) {
                                            "tracklist-tab open"
                                        } else {
                                            "tracklist-tab"
                                        },
                                        onclick: {
                                            let path = alternate.path().clone();
                                            move |_| selected.set(Some(path.clone()))
                                        },
                                        oncontextmenu: item_menu.opener(Enqueue::Tracklist(alternate.path().clone())),
                                        "{alternate.name()}"
                                    }
                                }
                            }
                        }
                        TrackList { tracks: tracks.clone(), album_artist: artist.name().clone() }
                    }
                }
            })}
        }
    }
}

/// Tracks, each of which is added to the queue alone when selected. If `grouped`, they are beside
/// their album's heading, as in a Set.
#[component]
fn TrackList(tracks: Vec<Track>, album_artist: Arc<str>, #[props(default)] grouped: bool) -> Element {
    let enqueuer = use_context::<Enqueuer>();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let add_title = enqueuer.add_title();
    let discs = several_discs(&tracks);

    rsx! {
        ol { class: if grouped { "tracks set-tracks" } else { "tracks" },
            for (index, track) in tracks.iter().enumerate() {
                li { key: "{index}",
                    button {
                        class: "track",
                        title: add_title.as_str(),
                        onclick: {
                            let item = Enqueue::Track(track.path().clone());
                            move |_| enqueuer.push(item.clone())
                        },
                        oncontextmenu: item_menu.opener(Enqueue::Track(track.path().clone())),
                        draggable: LibraryDrag::DRAGGABLE,
                        ondragstart: library_drag.starter(Enqueue::Track(track.path().clone())),
                        ondragend: library_drag.ender(),
                        span { class: "number", {track_number(track, discs)} }
                        span { class: "track-title",
                            "{track.title()}"
                            if *track.artist_text() != album_artist {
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

/// Whether the tracks shown together are from more than one disc, so that their disc numbers are
/// worth showing. A tracklist of only the second disc doesn't show them.
pub(crate) fn several_discs<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> bool {
    let mut discs = tracks.into_iter().map(Track::disc_number);
    let Some(first) = discs.next() else { return false };
    discs.any(|disc| disc != first)
}

/// A track's number, with its disc if `discs`, as in `2-03`.
pub(crate) fn track_number(track: &Track, discs: bool) -> String {
    let number = track.track_number().map(|number| number.to_string()).unwrap_or_default();
    match track.disc_number().filter(|_| discs) {
        Some(disc) => format!("{disc}-{number:0>2}"),
        None => number,
    }
}
