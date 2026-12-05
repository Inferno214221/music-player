//! The Playlists tab, with Lists and Sets together, and a page for each playlist.

use std::sync::Arc;

use dioxus::prelude::*;

use super::{
    artwork::ArtworkImage,
    enqueue::Enqueuer,
    format_time,
    library::{loaded, use_query},
    navigation::{Navigator, View},
    pages::{BackButton, PlayButtons, track_number},
};
use crate::{
    library::Library,
    playlist::{Listed, PlaylistFile, PlaylistKind, PlaylistName, UnknownType},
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

/// The filter in use, which the tab follows. It isn't saved, and every visit to the tab starts with
/// every playlist shown. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct ShownPlaylists(Signal<PlaylistFilter>);

impl ShownPlaylists {
    pub(super) fn new() -> Self {
        ShownPlaylists(Signal::new(PlaylistFilter::default()))
    }

    /// Shows every playlist again.
    pub(super) fn reset(mut self) {
        if *self.0.peek() != PlaylistFilter::default() {
            self.0.set(PlaylistFilter::default());
        }
    }
}

/// The kind of a playlist, as shown in the interface.
fn kind_label(kind: PlaylistKind) -> &'static str {
    match kind {
        PlaylistKind::List => "List",
        PlaylistKind::Set => "Set",
    }
}

/// `count` of something, such as `1 track` or `2 tracks`.
fn count(count: usize, singular: &str) -> String {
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

/// Chooses which kinds of playlist are shown.
#[component]
pub(super) fn PlaylistFilterControls() -> Element {
    let ShownPlaylists(mut filter) = use_context();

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
        }
    }
}

/// Every List and Set that the filter shows, by name.
#[component]
pub(super) fn PlaylistGrid() -> Element {
    let navigator = use_context::<Navigator>();
    let ShownPlaylists(filter) = use_context();
    let playlists = use_query(|| |library: &mut Library| PlaylistFile::all(library.data_dir()));

    rsx! {
        div { class: "page",
            {loaded(&playlists.read(), |playlists: &Vec<Listed>| {
                let filter = filter();
                let shown: Vec<&Listed> = playlists.iter()
                    .filter(|listed| filter.shows(listed.kind))
                    .collect();
                rsx! {
                    if shown.is_empty() {
                        div { class: "status", {filter.empty()} }
                    }
                    div { class: "grid",
                        for Listed { file, name, kind } in shown {
                            button {
                                key: "{file}",
                                class: "tile",
                                onclick: {
                                    let view = View::Playlist(file.clone());
                                    move |_| navigator.open(view.clone())
                                },
                                // Images come with creating playlists.
                                ArtworkImage { path: None, class: "tile-image" }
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

struct PlaylistDetails {
    name: PlaylistName,
    kind: PlaylistKind,
    tracks: Vec<Arc<Play>>,
    /// How many entries were left out, because they aren't in the library.
    missing: usize,
    unknown_type: Option<UnknownType>,
}

/// A List's tracks in order, or a Set's grouped by album.
#[component]
pub(super) fn PlaylistPage(file: PlaylistFile) -> Element {
    let navigator = use_context::<Navigator>();
    let enqueuer = use_context::<Enqueuer>();
    let details = use_query({
        let file = file.clone();
        move || {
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
                    tracks,
                    missing,
                    unknown_type,
                })
            }
        }
    });

    rsx! {
        div { class: "page",
            {loaded(&details.read(), |PlaylistDetails { name, kind, tracks, missing, unknown_type }| {
                let item = Enqueue::playlist(*kind, file.clone(), name.clone());
                let kind_label = kind_label(*kind);
                rsx! {
                    div { class: "album-page",
                        BackButton {}
                        div { class: "album-header",
                            ArtworkImage { path: None, class: "album-cover" }
                            div { class: "album-info",
                                h1 { "{name}" }
                                div { class: "detail", {format!("{kind_label} · {}", count(tracks.len(), "track"))} }
                            }
                            div { class: "album-actions",
                                PlayButtons { item }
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
                            PlaylistKind::List => list_tracks(tracks, navigator, enqueuer),
                            PlaylistKind::Set => set_tracks(tracks, navigator, enqueuer),
                        }
                    }
                }
            })}
        }
    }
}

/// Opens a page from within a row, without also selecting the row.
fn open_from_row(navigator: Navigator, view: View) -> impl FnMut(MouseEvent) {
    move |event| {
        event.stop_propagation();
        navigator.open(view.clone());
    }
}

/// A List's tracks, in order, with their covers, album artists and albums in columns, as in the
/// History tab. A track's own artist follows its title if it differs from the album artist. Each is added
/// to the queue alone when selected.
fn list_tracks(tracks: &[Arc<Play>], navigator: Navigator, enqueuer: Enqueuer) -> Element {
    rsx! {
        ol { class: "tracks",
            for (index, track) in tracks.iter().enumerate() {
                li { key: "{index}",
                    button {
                        class: "track list-track",
                        title: "Add to the queue",
                        onclick: {
                            let item = Enqueue::Track(track.path().clone());
                            move |_| enqueuer.push(item.clone())
                        },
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
                            onclick: open_from_row(navigator, View::Artist(track.artist().dir().clone())),
                            "{track.artist().name()}"
                        }
                        span {
                            class: "link detail",
                            onclick: open_from_row(navigator, View::Album(track.album().dir().clone())),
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
fn set_tracks(tracks: &[Arc<Play>], navigator: Navigator, enqueuer: Enqueuer) -> Element {
    rsx! {
        div { class: "set-groups",
            for group in tracks.chunk_by(|a, b| a.artist_dir() == b.artist_dir()) {
                {artist_group(group, navigator, enqueuer)}
            }
        }
    }
}

/// An album artist's tracks in a Set, grouped by album. Never empty.
fn artist_group(group: &[Arc<Play>], navigator: Navigator, enqueuer: Enqueuer) -> Element {
    let artist = group[0].artist();

    rsx! {
        div { key: "{artist.dir()}", class: "set-group",
            div { class: "set-heading",
                ArtworkImage {
                    path: artist.mug().map(|mug| mug.to_path_buf()),
                    class: "set-image",
                }
                button {
                    class: "link",
                    onclick: open_from_row(navigator, View::Artist(artist.dir().clone())),
                    "{artist.name()}"
                }
            }
            div { class: "set-albums",
                for album_group in group.chunk_by(|a, b| a.album_dir() == b.album_dir()) {
                    {album_group_of(album_group, navigator, enqueuer)}
                }
            }
        }
    }
}

/// An album's tracks in a Set. Never empty.
fn album_group_of(group: &[Arc<Play>], navigator: Navigator, enqueuer: Enqueuer) -> Element {
    let first = &group[0];
    let (album, artist) = (first.album(), first.artist());
    // Disc numbers are only shown if there is more than one disc.
    let discs = group.iter().any(|track| track.disc_number().is_some_and(|disc| disc > 1));

    rsx! {
        div { key: "{album.dir()}", class: "set-group",
            div { class: "set-heading",
                ArtworkImage {
                    path: album.cover().map(|cover| cover.to_path_buf()),
                    class: "set-image",
                }
                button {
                    class: "link",
                    onclick: open_from_row(navigator, View::Album(album.dir().clone())),
                    "{album.title()}"
                }
            }
            ol { class: "tracks set-tracks",
                for track in group {
                    li { key: "{track.path()}",
                        button {
                            class: "track",
                            title: "Add to the queue",
                            onclick: {
                                let item = Enqueue::Track(track.path().clone());
                                move |_| enqueuer.push(item.clone())
                            },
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
