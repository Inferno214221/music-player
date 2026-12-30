use std::sync::Arc;

use diesel::QueryResult;
use dioxus::prelude::*;

use super::{
    Live,
    artwork::ArtworkImage,
    enqueue::Enqueuer,
    icons::{Icon, IconAction},
    library::{loaded, use_query},
    navigation::{LyricsSong, Navigator, Page, View},
    notices::sentence_case,
    pages::{BackButton, Backdrop},
};
use crate::{
    library::Library,
    lyrics::Lyrics,
    model::TrackPath,
    queue::{Enqueue, Play, PlayReader},
};

/// Marks the line nearest the centre of the page as it scrolls, which the stylesheet makes the
/// largest, and keeps the line being sung in the centre. It runs in the webview, as asking it where
/// each line is on every scroll would lag.
const CAROUSEL: &str = include_str!("carousel.js");

/// What the lyrics page shows for a song.
struct SongLyrics {
    track: TrackPath,
    /// `None` if the song isn't in the library.
    song: Option<Arc<Play>>,
    /// Its lyrics, if it has any, or why they couldn't be read, which is shown in place of them.
    lyrics: Result<Option<Arc<Lyrics>>, String>,
}

impl SongLyrics {
    fn read(track: TrackPath, library: &mut Library) -> QueryResult<Self> {
        let song = PlayReader::new(library).find(&track)?;
        let lyrics = Lyrics::read(library.root(), &track)
            .map(|lyrics| lyrics.map(Arc::new))
            .map_err(|error| error.to_string());
        Ok(SongLyrics { track, song, lyrics })
    }
}

/// A song's details, above its lyrics, which scroll by themselves. While it's synchronised, it
/// shows whichever song is current, and its lyrics follow the song. Otherwise, it stays on one song
/// and doesn't react to what is playing.
#[component]
pub(super) fn LyricsPage(song: ReadSignal<LyricsSong>) -> Element {
    let Live { state, .. } = use_context();
    let synced = *song.read() == LyricsSong::Current;
    // Only changes with the song, rather than with everything about the player's state, and stays
    // the same as synchronising is turned off.
    let track = use_memo(move || match &*song.read() {
        LyricsSong::Song(track) => Some(track.clone()),
        LyricsSong::Current => state.read().current_track().map(|track| track.path().clone()),
    });
    let details = use_query(move || {
        let track = track();
        move |library: &mut Library| track.map(|track| SongLyrics::read(track, library)).transpose()
    });
    // The song that was last shown while synchronised.
    let mut followed = use_hook(|| CopyValue::new(None::<TrackPath>));

    let details = details.read();
    let read = match &*details {
        Some(Ok(details)) => details.as_ref().map(|details| &details.track),
        _ => None,
    };
    // Once the page moves on to another song, the lyrics of the one before must start from the top.
    let restart = synced && followed.read().as_ref().is_some_and(|followed| Some(followed) != read);
    if followed.peek().as_ref() != read.filter(|_| synced) {
        followed.set(read.filter(|_| synced).cloned());
    }
    // While another song is read, the one before stays if it's being followed, rather than the page
    // flashing. Otherwise, a different page was opened.
    let details = if synced || read == track.read().as_ref() { &*details } else { &None };

    rsx! {
        div { class: "lyrics-page",
            BackButton {}
            {loaded(details, |details| match details {
                Some(SongLyrics { track, song: Some(song), lyrics }) => rsx! {
                    // The album's own background, else the artist's, as on the album's page.
                    Backdrop {
                        path: song.album().background()
                            .or(song.artist().background())
                            .map(|background| background.to_path_buf()),
                    }
                    SongHeader { song: Arc::clone(song), synced }
                    match lyrics {
                        // A list of one, as only a list's keys replace what they key.
                        Ok(Some(lyrics)) => rsx! {
                            for track in [track] {
                                Carousel { key: "{track}", lyrics: Arc::clone(lyrics), synced, restart }
                            }
                        },
                        Ok(None) => rsx! { div { class: "status", "This song has no lyrics." } },
                        Err(error) => rsx! {
                            div { class: "status",
                                {sentence_case(&format!("can't read this song's lyrics: {error}"))}
                            }
                        },
                    }
                },
                Some(SongLyrics { track, song: None, .. }) => rsx! {
                    div { class: "lyrics-message",
                        "This song isn't in the library."
                        div { class: "album-actions",
                            SyncToggle { synced, track: track.clone() }
                        }
                    }
                },
                None => rsx! { div { class: "lyrics-message", "Nothing is playing." } },
            })}
        }
    }
}

/// Turns synchronising with the current song on, or off, which stays on `track`, the song shown.
#[component]
fn SyncToggle(synced: bool, track: TrackPath) -> Element {
    let navigator = use_context::<Navigator>();
    let (name, description, class) = if synced {
        ("Stop Syncing", "stay on this song", "action sync-toggle open")
    } else {
        ("Sync", "follow what is playing", "action sync-toggle")
    };

    rsx! {
        IconAction {
            icon: Icon::Sync,
            name,
            description,
            class,
            onclick: move |_| {
                let song = if synced { LyricsSong::Song(track.clone()) } else { LyricsSong::Current };
                navigator.change_current(View::Lyrics(song));
            },
        }
    }
}

/// The song's cover, title and artist, with links to its album artist and album, and the sync toggle
/// and Enqueue beneath.
#[component]
fn SongHeader(song: Arc<Play>, synced: bool) -> Element {
    let navigator = use_context::<Navigator>();
    let enqueuer = use_context::<Enqueuer>();
    let item = Enqueue::Track(song.path().clone());
    let open = move |view: View| move |_: MouseEvent| navigator.open(view.clone());

    rsx! {
        header { class: "lyrics-header",
            ArtworkImage {
                path: song.album().cover().map(|cover| cover.to_path_buf()),
                class: "lyrics-cover",
            }
            div { class: "album-info",
                // The song's artist only where it differs from the album's, as on album pages.
                h1 {
                    "{song.title()}"
                    if *song.artist_text() != *song.artist().name() {
                        span { class: "detail", " - {song.artist_text()}" }
                    }
                }
                div {
                    button {
                        class: "link",
                        onclick: open(View::Artist(song.artist().dir().clone())),
                        "{song.artist().name()}"
                    }
                    " - "
                    button {
                        class: "link",
                        onclick: open(View::Album(song.album().dir().clone())),
                        "{song.album().title()}"
                    }
                }
                div { class: "album-actions",
                    SyncToggle { synced, track: song.path().clone() }
                    IconAction {
                        icon: Icon::Enqueue,
                        name: enqueuer.enqueue_label(),
                        onclick: move |_| enqueuer.push(item.clone()),
                    }
                }
            }
        }
    }
}

/// Lyrics, line by line, with the line nearest the centre the largest. If `synced`, the line being
/// sung is kept in the centre, and they can't be scrolled by hand, unless they have no times. If
/// `restart`, they start from the top, rather than where the page was scrolled.
#[component]
fn Carousel(lyrics: Arc<Lyrics>, synced: ReadSignal<bool>, restart: bool) -> Element {
    let Live { position, .. } = use_context();
    let navigator = use_context::<Navigator>();
    // What's shown for an empty line, and its class.
    let (timed, gap, gap_class) = match &*lyrics {
        // A gap in the singing, which would otherwise look like nothing is current.
        Lyrics::Synced(_) => (true, "♪", None),
        // A gap between verses, which is never the largest line. It still needs some text, to be as
        // tall as a line.
        Lyrics::Plain(_) => (false, "\u{a0}", Some("verse-gap")),
    };
    let following = timed && synced();
    // Before the page is made, which returns to where it was scrolled. That would get in the way of
    // following the song.
    use_hook(|| {
        if following || restart {
            navigator.scrolled(0.0);
        }
    });
    // Only changes with the line, rather than with the position, which isn't read unless it's
    // followed.
    let current = use_memo({
        let lyrics = Arc::clone(&lyrics);
        move || if synced() { lyrics.current(position()) } else { None }
    });
    // Before the first line, it waits in the centre, without being lit up.
    let waiting = following && current().is_none();
    let followed = following.then(|| current().unwrap_or(0).to_string());
    let class = if following { "lyrics following" } else { "lyrics" };

    rsx! {
        Page { class,
            ol {
                class: if waiting { "lines waiting" } else { "lines" },
                // Read by carousel.js, which centres the line.
                "data-current": followed,
                onmounted: |_| {
                    document::eval(CAROUSEL);
                },
                for (index, line) in lyrics.lines().enumerate() {
                    if line.is_empty() {
                        li { key: "{index}", class: gap_class, {gap} }
                    } else {
                        li { key: "{index}", {line} }
                    }
                }
            }
        }
    }
}
