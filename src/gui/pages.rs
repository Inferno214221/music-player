//! Pages for a single artist or album.

use diesel::QueryResult;
use dioxus::prelude::*;

use super::{
    artwork::ArtworkImage,
    enqueue::Enqueuer,
    TrackSummary,
    format_time,
    grids::AlbumTile,
    item_menu::ItemMenu,
    library::{loaded, use_query},
    navigation::{Navigator, View},
    sorting::Sorts,
};
use crate::{
    library::Library,
    model::{Album, AlbumDir, ArcStr, Artist, ArtistDir, Track, Tracklist, TracklistPath},
    queue::Enqueue,
};

/// Returns to the previous view.
#[component]
pub(super) fn BackButton() -> Element {
    let navigator = use_context::<Navigator>();
    rsx! {
        button { class: "back", title: "Back", onclick: move |_| navigator.back(), "←" }
    }
}

/// Adds an item to the end of the queue, or of the playlist open in its place, as it is or
/// shuffled.
#[component]
pub(super) fn EnqueueButtons(item: Enqueue) -> Element {
    let enqueuer = use_context::<Enqueuer>();
    let shuffled = item.clone().shuffled();
    rsx! {
        div { class: "play-buttons",
            button { class: "action", onclick: move |_| enqueuer.push(item.clone()), "▶ {enqueuer.enqueue_label()}" }
            if let Some(label) = enqueuer.shuffle_label() {
                button { class: "action", onclick: move |_| enqueuer.push(shuffled.clone()), "🔀 {label}" }
            }
        }
    }
}

/// The artist's background, fading into the page's colour, without a placeholder.
#[component]
fn Backdrop(artist: Artist) -> Element {
    rsx! {
        div { class: "backdrop",
            ArtworkImage {
                path: artist.background().map(|background| background.to_path_buf()),
                class: "backdrop-image",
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
pub(super) fn ArtistPage(dir: ArtistDir) -> Element {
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
        div { class: "page",
            {loaded(&details.read(), |ArtistDetails { artist, albums }| rsx! {
                // Its background, stylised name and buttons open the artist's menu.
                div {
                    class: "hero",
                    oncontextmenu: item_menu.opener(Enqueue::Artist(dir.clone())),
                    Backdrop { artist: artist.clone() }
                    BackButton {}
                    div { class: "hero-name",
                        ArtworkImage {
                            path: artist.icon().map(|name| name.to_path_buf()),
                            class: "stylised-name",
                            fallback: rsx! { h1 { "{artist.name()}" } },
                        }
                    }
                    div { class: "hero-actions",
                        EnqueueButtons { item: Enqueue::Artist(dir.clone()) }
                    }
                }
                div { class: "grid",
                    for album in albums {
                        AlbumTile {
                            key: "{album.dir()}",
                            album: album.clone(),
                            detail: album.original_date()
                                .map(|date| ArcStr::from(date.year().to_string()))
                                .unwrap_or_else(|| "".into()),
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
    /// Every tracklist except the default.
    alternates: Vec<Tracklist>,
}

/// An album with the tracks of its default tracklist, or of an alternate one if given. Without a
/// default, every track is shown.
#[component]
pub(super) fn AlbumPage(dir: AlbumDir, tracklist: Option<TracklistPath>) -> Element {
    let navigator = use_context::<Navigator>();
    let item_menu = use_context::<ItemMenu>();
    let details = use_query({
        let (dir, tracklist) = (dir.clone(), tracklist.clone());
        move || {
            let (dir, tracklist) = (dir.clone(), tracklist.clone());
            move |library: &mut Library| -> QueryResult<_> {
                let album = library.album(&dir)?;
                let artist = library.artist(album.artist_dir())?;
                // The default tracklist can leave tracks out, such as bonus or hidden tracks.
                let tracks = match (&tracklist, library.default_tracklist(&dir)?) {
                    (Some(tracklist), _) => library.tracklist_tracks(tracklist)?,
                    (None, Some(default)) => library.tracklist_tracks(default.path())?,
                    (None, None) => library.tracks(&dir)?,
                };
                let mut alternates = library.tracklists(&dir)?;
                alternates.retain(|tracklist| !tracklist.is_default());
                Ok(AlbumDetails { album, artist, tracks, alternates })
            }
        }
    });
    let item = match &tracklist {
        Some(tracklist) => Enqueue::Tracklist(tracklist.clone()),
        None => Enqueue::Album(dir.clone()),
    };

    rsx! {
        div { class: "page",
            {loaded(&details.read(), |AlbumDetails { album, artist, tracks, alternates }| {
                let open = tracklist.as_ref()
                    .and_then(|path| alternates.iter().find(|tracklist| tracklist.path() == path));
                let artist_view = View::Artist(artist.dir().clone());
                rsx! {
                    // Its background, cover, title and buttons open the album's or tracklist's
                    // menu. Tracks and other tracklists open their own.
                    div {
                        class: "album-page",
                        oncontextmenu: item_menu.opener(item.clone()),
                        Backdrop { artist: artist.clone() }
                        BackButton {}
                        div { class: "album-header",
                            ArtworkImage {
                                path: album.cover().map(|cover| cover.to_path_buf()),
                                class: "album-cover",
                            }
                            div { class: "album-info",
                                h1 { "{album.title()}" }
                                if let Some(open) = open {
                                    div { class: "tracklist-name", "{open.name()}" }
                                }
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
                            }
                            // At the bottom right, as on the artist page.
                            div { class: "album-actions",
                                EnqueueButtons { item: item.clone() }
                            }
                        }
                        if tracklist.is_none() && !alternates.is_empty() {
                            div { class: "alternates",
                                span { class: "detail", "Other tracklists:" }
                                for alternate in alternates {
                                    button {
                                        key: "{alternate.path()}",
                                        class: "chip",
                                        onclick: {
                                            let view = View::Tracklist(dir.clone(), alternate.path().clone());
                                            move |_| navigator.open(view.clone())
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

/// Tracks, each of which is added to the queue alone when selected.
#[component]
fn TrackList(tracks: Vec<Track>, album_artist: ArcStr) -> Element {
    let enqueuer = use_context::<Enqueuer>();
    let item_menu = use_context::<ItemMenu>();
    let add_title = enqueuer.add_title();
    // Disc numbers are only shown if there is more than one disc.
    let discs = tracks.iter().any(|track| track.disc_number().is_some_and(|disc| disc > 1));

    rsx! {
        ol { class: "tracks",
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

/// A track's number, with its disc if `discs`, as in `2-03`.
pub(super) fn track_number(track: &Track, discs: bool) -> String {
    let number = track.track_number().map(|number| number.to_string()).unwrap_or_default();
    match track.disc_number().filter(|_| discs) {
        Some(disc) => format!("{disc}-{number:0>2}"),
        None => number,
    }
}
