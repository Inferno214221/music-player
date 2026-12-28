use std::sync::Arc;

use diesel::QueryResult;
use dioxus::prelude::*;

use super::{
    artwork::ArtworkImage,
    library::{loaded, use_query},
    navigation::{Navigator, Page, View},
    notices::sentence_case,
    pages::BackButton,
};
use crate::{
    library::Library,
    lyrics::Lyrics,
    model::TrackPath,
    queue::{Play, PlayReader},
};

/// Marks the line nearest the centre of the page as it scrolls, which the stylesheet makes the
/// largest. It runs in the webview, as asking it where each line is on every scroll would lag.
const CAROUSEL: &str = include_str!("carousel.js");

/// What a song's lyrics page shows.
struct SongLyrics {
    song: Arc<Play>,
    /// Its lyrics, if it has any, or why they couldn't be read, which is shown in place of them.
    lyrics: Result<Option<Lyrics>, String>,
}

impl SongLyrics {
    /// `None` if the song isn't in the library.
    fn read(path: &TrackPath, library: &mut Library) -> QueryResult<Option<Self>> {
        let Some(song) = PlayReader::new(library).find(path)? else { return Ok(None) };
        let lyrics = Lyrics::read(library.root(), path).map_err(|error| error.to_string());
        Ok(Some(SongLyrics { song, lyrics }))
    }
}

/// A song's details, above its lyrics, which scroll by themselves.
#[component]
pub(super) fn LyricsPage(track: TrackPath) -> Element {
    let details = use_query(move || {
        let track = track.clone();
        move |library: &mut Library| SongLyrics::read(&track, library)
    });

    rsx! {
        div { class: "lyrics-page",
            BackButton {}
            {loaded(&details.read(), |details| match details {
                Some(SongLyrics { song, lyrics }) => rsx! {
                    SongHeader { song: Arc::clone(song) }
                    match lyrics {
                        Ok(Some(lyrics)) => rsx! { Carousel { lyrics: lyrics.clone() } },
                        Ok(None) => rsx! { div { class: "status", "This song has no lyrics." } },
                        Err(error) => rsx! {
                            div { class: "status",
                                {sentence_case(&format!("can't read this song's lyrics: {error}"))}
                            }
                        },
                    }
                },
                None => rsx! { div { class: "status", "This song isn't in the library." } },
            })}
        }
    }
}

/// The song's cover, title and artist, with links to its album artist and album.
#[component]
fn SongHeader(song: Arc<Play>) -> Element {
    let navigator = use_context::<Navigator>();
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
                button {
                    class: "link",
                    onclick: open(View::Artist(song.artist().dir().clone())),
                    "{song.artist().name()}"
                }
                button {
                    class: "link",
                    onclick: open(View::Album(song.album().dir().clone())),
                    "{song.album().title()}"
                }
            }
        }
    }
}

/// Lyrics, line by line, scrolled by hand. The line nearest the centre is the largest.
#[component]
fn Carousel(lyrics: Lyrics) -> Element {
    // What's shown for an empty line, and its class.
    let (gap, gap_class) = match &lyrics {
        // A gap in the singing, which would otherwise look like nothing is current.
        Lyrics::Synced(_) => ("♪", None),
        // A gap between verses, which is never the largest line. It still needs some text, to be as
        // tall as a line.
        Lyrics::Plain(_) => ("\u{a0}", Some("verse-gap")),
    };

    rsx! {
        Page { class: "lyrics",
            ol {
                class: "lines",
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
