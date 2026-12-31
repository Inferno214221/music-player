use std::{hash::{DefaultHasher, Hash, Hasher}, path::PathBuf, sync::Arc};

use diesel::QueryResult;
use dioxus::prelude::*;

use super::artist_album::{BackButton, Backdrop};
use crate::gui::{
    Live,
    WindowFocus,
    components::{
        artwork::ArtworkImage,
        icons::{Icon, IconAction},
        notices::{NoticeList, sentence_case},
    },
    library::{loaded, use_query},
    navigation::{LyricsSong, Navigator, Page, View},
    sidebar::enqueue::Enqueuer,
};
use crate::{
    artwork::BookletPage,
    library::Library,
    lyrics::{Lyrics, LyricsFile},
    model::TrackPath,
    platform::{Files, SystemFiles},
    queue::{Enqueue, Play, PlayReader},
};

/// Marks the line nearest the centre of the page as it scrolls, which the stylesheet makes the
/// largest, and keeps the line being sung in the centre. It runs in the webview, as asking it where
/// each line is on every scroll would lag.
const CAROUSEL: &str = include_str!("carousel.js");

/// Zooms the booklet page by scrolling or pinching, and moves it by dragging. It also runs in the
/// webview, to keep up with them.
const BOOKLET_ZOOM: &str = include_str!("booklet.js");

/// What the lyrics page shows for a song.
struct SongLyrics {
    track: TrackPath,
    /// `None` if the song isn't in the library.
    song: Option<Arc<Play>>,
    /// The file its lyrics are in, if it has one, even if that has no lines or can't be read.
    file: Option<PathBuf>,
    /// Its lyrics, if it has any, or why they couldn't be read, which is shown in place of them.
    lyrics: Result<Option<Arc<Lyrics>>, String>,
    /// Differs once its lyrics are edited.
    version: u64,
    booklet_page: Option<BookletPage>,
}

impl SongLyrics {
    fn read(track: TrackPath, library: &mut Library) -> QueryResult<Self> {
        let song = PlayReader::new(library).find(&track)?;
        let (file, lyrics) = match LyricsFile::find(library.root(), &track) {
            Some(LyricsFile { path, lyrics }) => (Some(path), lyrics.map_err(|error| error.to_string())),
            None => (None, Ok(None)),
        };
        let booklet_page = BookletPage::find(library.root(), &track);
        let mut hasher = DefaultHasher::new();
        lyrics.hash(&mut hasher);
        let lyrics = lyrics.map(|lyrics| lyrics.map(Arc::new));
        Ok(SongLyrics { track, song, file, lyrics, version: hasher.finish(), booklet_page })
    }
}

/// A song's details, above its lyrics, which scroll by themselves. While it's synchronised, it
/// shows whichever song is current, and its lyrics follow the song. Otherwise, it stays on one song
/// and doesn't react to what is playing. Its lyrics are read again whenever the window regains
/// focus, in case they were edited elsewhere. The song's booklet page can be shown in place of them.
#[component]
pub(crate) fn LyricsPage(song: ReadSignal<LyricsSong>) -> Element {
    let Live { state, .. } = use_context();
    let focus = use_context::<WindowFocus>();
    let synced = *song.read() == LyricsSong::Current;
    // Only changes with the song, rather than with everything about the player's state, and stays
    // the same as synchronising is turned off.
    let track = use_memo(move || match &*song.read() {
        LyricsSong::Song(track) => Some(track.clone()),
        LyricsSong::Current => state.read().current_track().map(|track| track.path().clone()),
    });
    // Increases whenever the lyrics are reloaded.
    let mut reloads = use_signal(|| 0_u64);
    // Whether booklet pages are shown, for the songs that have one. It stays on as the song changes.
    let show_booklet = use_signal(|| false);
    let details = use_query(move || {
        focus.track();
        reloads.read();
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
                Some(SongLyrics { track, song: Some(song), file, lyrics, version, booklet_page }) => rsx! {
                    // The album's own background, else the artist's, as on the album's page.
                    Backdrop {
                        path: song.album().background()
                            .or(song.artist().background())
                            .map(|background| background.to_path_buf()),
                    }
                    SongHeader {
                        song: Arc::clone(song),
                        synced,
                        file: file.clone(),
                        show_booklet,
                        has_booklet_page: booklet_page.is_some(),
                        onreload: move |_| reloads += 1,
                    }
                    // Each is a list of one, as only a list's keys replace what they key. Edited
                    // lyrics are replaced too, but stay where they were scrolled.
                    match (booklet_page.as_ref().filter(|_| show_booklet()), lyrics) {
                        (Some(page), _) => rsx! {
                            for track in [track] {
                                BookletImage { key: "{track}", page: page.clone(), restart }
                            }
                        },
                        (None, Ok(Some(lyrics))) => rsx! {
                            for track in [track] {
                                Carousel { key: "{version} {track}", lyrics: Arc::clone(lyrics), synced, restart }
                            }
                        },
                        (None, Ok(None)) => rsx! { div { class: "status", "This song has no lyrics." } },
                        (None, Err(error)) => rsx! {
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
        ("Stop Syncing", "stay on this song", "action page-toggle open")
    } else {
        ("Sync", "follow what is playing", "action page-toggle")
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

/// Shows booklet pages in place of lyrics, or stops showing them. Disabled for a song without one,
/// even while it's on, as it then applies to the songs that follow.
#[component]
fn BookletToggle(show_booklet: Signal<bool>, has_booklet_page: bool) -> Element {
    let (name, description, class) = if show_booklet() {
        ("Hide Booklet Page", "show the lyrics instead", "action page-toggle open")
    } else {
        ("Show Booklet Page", "in place of the lyrics", "action page-toggle")
    };

    rsx! {
        IconAction {
            icon: Icon::BookletPage,
            name,
            description,
            class,
            disabled: !has_booklet_page,
            onclick: move |_| show_booklet.toggle(),
        }
    }
}

/// Opens the song's lyrics file in the system's default application for it. Disabled without one.
#[component]
fn OpenInEditor(file: Option<PathBuf>) -> Element {
    let mut notices = use_context::<NoticeList>();

    rsx! {
        IconAction {
            icon: Icon::OpenInEditor,
            name: "Open in Editor",
            description: "open the lyrics in the default application for them",
            disabled: file.is_none(),
            onclick: move |_| {
                if let Some(Err(error)) = file.as_deref().map(SystemFiles::open) {
                    notices.error(format!("can't open the lyrics: {error}"));
                }
            },
        }
    }
}

/// The song's cover, title and artist, with links to its album artist and album, and the sync and
/// booklet page toggles, Enqueue, Open in Editor and Reload beneath. Its lyrics are in `file`, and
/// reloading calls `onreload`, to read them again. On desktops, only the actions are shown while it's
/// synchronised, as the now-playing panel beside the page shows the same song.
#[component]
fn SongHeader(
    song: Arc<Play>,
    synced: bool,
    file: Option<PathBuf>,
    show_booklet: Signal<bool>,
    has_booklet_page: bool,
    onreload: EventHandler,
) -> Element {
    let navigator = use_context::<Navigator>();
    let enqueuer = use_context::<Enqueuer>();
    let item = Enqueue::Track(song.path().clone());
    let open = move |view: View| move |_: MouseEvent| navigator.open(view.clone());
    let actions_only = cfg!(desktop) && synced;

    rsx! {
        header { class: if actions_only { "lyrics-header actions-only" } else { "lyrics-header" },
            if !actions_only {
                ArtworkImage {
                    path: song.album().cover().map(|cover| cover.to_path_buf()),
                    class: "lyrics-cover",
                }
            }
            div { class: "album-info",
                if !actions_only {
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
                }
                div { class: "album-actions",
                    SyncToggle { synced, track: song.path().clone() }
                    BookletToggle { show_booklet, has_booklet_page }
                    IconAction {
                        icon: Icon::Enqueue,
                        name: enqueuer.enqueue_label(),
                        onclick: move |_| enqueuer.push(item.clone()),
                    }
                    // Only desktops have an editor to open it in, and so a way for it to change
                    // elsewhere.
                    if cfg!(desktop) {
                        OpenInEditor { file }
                        IconAction {
                            icon: Icon::Reload,
                            name: "Reload",
                            description: "read the lyrics and booklet page again, in case they were changed elsewhere",
                            onclick: move |_| onreload.call(()),
                        }
                    }
                }
            }
        }
    }
}

/// A song's booklet page, whole, and no larger than its actual size until it's zoomed, after which
/// it can be moved. It isn't a [`Page`], so the lyrics are still scrolled as they were once they're
/// shown again, unless `restart`, as they're then another song's.
#[component]
fn BookletImage(page: BookletPage, restart: bool) -> Element {
    let navigator = use_context::<Navigator>();
    use_hook(|| {
        if restart {
            navigator.scrolled(0.0);
        }
    });
    let BookletPage { path, version } = page;

    rsx! {
        div {
            class: "booklet",
            onmounted: |_| {
                document::eval(BOOKLET_ZOOM);
            },
            ArtworkImage {
                path,
                version,
                class: "booklet-image",
                // A thumbnail's small print couldn't be read.
                full_size: true,
                fallback: rsx! { span { class: "detail", "Can't show this song's booklet page." } },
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
