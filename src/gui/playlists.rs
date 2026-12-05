//! The Playlists tab, with Lists and Sets together, and a page for each playlist.

use std::sync::Arc;

use dioxus::prelude::*;

use super::{
    artwork::ArtworkImage,
    enqueue::Enqueuer,
    format_time,
    layout::SavedLayout,
    library::{SharedLibrary, loaded, use_query},
    navigation::{Navigator, View},
    notices::NoticeList,
    pages::{BackButton, PlayButtons, track_number},
};
use crate::{
    library::Library,
    playlist::{AnyPlaylistFile, Listed, PlaylistName},
    queue::{Enqueue, Play, Resolved},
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
    pub(super) const ALL: [PlaylistFilter; 3] =
        [PlaylistFilter::All, PlaylistFilter::Lists, PlaylistFilter::Sets];

    fn label(self) -> &'static str {
        match self {
            PlaylistFilter::All => "All",
            PlaylistFilter::Lists => "Lists",
            PlaylistFilter::Sets => "Sets",
        }
    }

    /// The name that it is saved as.
    pub(super) fn name(self) -> &'static str {
        match self {
            PlaylistFilter::All => "all",
            PlaylistFilter::Lists => "lists",
            PlaylistFilter::Sets => "sets",
        }
    }

    pub(super) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.name() == name)
    }

    fn shows(self, file: &AnyPlaylistFile) -> bool {
        match self {
            PlaylistFilter::All => true,
            PlaylistFilter::Lists => !file.is_set(),
            PlaylistFilter::Sets => file.is_set(),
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

/// The filter in use, which the tab follows. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct ShownPlaylists(pub(super) Signal<PlaylistFilter>);

/// The kind of a playlist, as shown in the interface.
fn kind_label(file: &AnyPlaylistFile) -> &'static str {
    match file {
        AnyPlaylistFile::List(_) => "List",
        AnyPlaylistFile::Set(_) => "Set",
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

/// Chooses which kinds of playlist are shown, and saves the choice.
#[component]
pub(super) fn PlaylistFilterControls() -> Element {
    let library = use_context::<SharedLibrary>();
    let notices = use_context::<NoticeList>();
    let ShownPlaylists(mut filter) = use_context();

    rsx! {
        div { class: "sort filter",
            for each in PlaylistFilter::ALL {
                button {
                    key: "{each.name()}",
                    class: if each == filter() { "tab open" } else { "tab" },
                    onclick: {
                        let library = library.clone();
                        move |_| {
                            filter.set(each);
                            SavedLayout::save_playlist_filter(library.clone(), notices, each);
                        }
                    },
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
    let playlists = use_query(|| |library: &mut Library| AnyPlaylistFile::all(library.data_dir()));

    rsx! {
        div { class: "page",
            {loaded(&playlists.read(), |playlists: &Vec<Listed>| {
                let filter = filter();
                let shown: Vec<&Listed> = playlists.iter()
                    .filter(|listed| filter.shows(&listed.file))
                    .collect();
                rsx! {
                    if shown.is_empty() {
                        div { class: "status", {filter.empty()} }
                    }
                    div { class: "grid",
                        for Listed { file, name } in shown {
                            button {
                                key: "{kind_label(file)}/{file}",
                                class: "tile",
                                onclick: {
                                    let view = View::Playlist(file.clone());
                                    move |_| navigator.open(view.clone())
                                },
                                // Images come with creating playlists.
                                ArtworkImage { path: None, class: "tile-image" }
                                div { class: "tile-title", "{name}" }
                                div { class: "tile-detail", {kind_label(file)} }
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
    tracks: Vec<Arc<Play>>,
    /// How many entries were left out, because they aren't in the library.
    missing: usize,
}

/// A List's tracks in order, or a Set's grouped by album.
#[component]
pub(super) fn PlaylistPage(file: AnyPlaylistFile) -> Element {
    let navigator = use_context::<Navigator>();
    let enqueuer = use_context::<Enqueuer>();
    let details = use_query({
        let file = file.clone();
        move || {
            let file = file.clone();
            move |library: &mut Library| -> Result<_, storage::Error> {
                let (name, Resolved { tracks, missing }) = file.resolve(library)?;
                Ok(PlaylistDetails { name, tracks, missing: missing.len() })
            }
        }
    });

    rsx! {
        div { class: "page",
            {loaded(&details.read(), |PlaylistDetails { name, tracks, missing }| {
                let kind = kind_label(&file);
                rsx! {
                    div { class: "album-page",
                        BackButton {}
                        div { class: "album-header",
                            ArtworkImage { path: None, class: "album-cover" }
                            div { class: "album-info",
                                h1 { "{name}" }
                                div { class: "detail", {format!("{kind} · {}", count(tracks.len(), "track"))} }
                            }
                            div { class: "album-actions",
                                PlayButtons { item: Enqueue::playlist(file.clone(), name.clone()) }
                            }
                        }
                        if *missing > 0 {
                            div { class: "status", {missing_text(*missing)} }
                        } else if tracks.is_empty() {
                            div { class: "status", "This {kind} is empty." }
                        }
                        match file {
                            AnyPlaylistFile::List(_) => list_tracks(tracks, navigator, enqueuer),
                            AnyPlaylistFile::Set(_) => set_tracks(tracks, navigator, enqueuer),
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

/// A List's tracks, in order, with their albums. Each is added to the queue alone when selected.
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
                        span { class: "track-title",
                            "{track.title()}"
                            span { class: "detail", " - {track.artist_text()}" }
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

/// A Set's tracks, which are in library order, grouped by album beside its cover, title and album
/// artist. Each is added to the queue alone when selected.
fn set_tracks(tracks: &[Arc<Play>], navigator: Navigator, enqueuer: Enqueuer) -> Element {
    rsx! {
        div { class: "set-groups",
            for group in tracks.chunk_by(|a, b| a.album_dir() == b.album_dir()) {
                {set_group(group, navigator, enqueuer)}
            }
        }
    }
}

/// An album's tracks in a Set. Never empty.
fn set_group(group: &[Arc<Play>], navigator: Navigator, enqueuer: Enqueuer) -> Element {
    let first = &group[0];
    let (album, artist) = (first.album(), first.artist());
    // Disc numbers are only shown if there is more than one disc.
    let discs = group.iter().any(|track| track.disc_number().is_some_and(|disc| disc > 1));

    rsx! {
        div { key: "{album.dir()}", class: "set-group",
            div { class: "set-album",
                ArtworkImage {
                    path: album.cover().map(|cover| cover.to_path_buf()),
                    class: "set-cover",
                }
                button {
                    class: "link",
                    onclick: open_from_row(navigator, View::Album(album.dir().clone())),
                    "{album.title()}"
                }
                button {
                    class: "link detail",
                    onclick: open_from_row(navigator, View::Artist(artist.dir().clone())),
                    "{artist.name()}"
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
