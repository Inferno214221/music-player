use std::time::Duration;

use dioxus::prelude::*;

use super::video_artwork::{VideoArtwork, VideoCover};
use crate::gui::{
    Live,
    Remote,
    components::{artwork::{ArtworkImage, Source}, icons::{Icon, ThemeIcon}, notices::NoticeList},
    format_time,
    library::{LibrarySwitch, SharedSettings},
    navigation::{LyricsSong, Navigator, View},
};
use crate::{audio::Volume, model::ArcPath, player::{Command, PlayerState}};

/// Opens views from the panel. On phones, that also shows the content area's pane. Cheap to copy.
#[derive(Clone, Copy)]
struct ViewOpener {
    navigator: Navigator,
    #[cfg(not(desktop))]
    panes: crate::gui::window::panes::Panes,
}

impl ViewOpener {
    fn use_new() -> Self {
        ViewOpener {
            navigator: use_context(),
            #[cfg(not(desktop))]
            panes: use_context(),
        }
    }

    fn open(self, view: View) {
        self.navigator.open(view);
        #[cfg(not(desktop))]
        self.panes.show_content();
    }
}

/// The current track and its controls, at the top of the sidebar. While the queue is expanded, it
/// is a single row, without the lyrics and settings buttons, seek bar or settings.
#[component]
pub(crate) fn NowPlaying(queue_expanded: bool) -> Element {
    let settings_shown = use_signal(|| false);

    rsx! {
        section { class: "now-playing",
            Cover {}
            TrackInfo {}
            Buttons { full: !queue_expanded, settings_shown }
            if !queue_expanded {
                if settings_shown() {
                    Settings {}
                }
                SeekBar {}
            }
        }
    }
}

/// The current track's cover: its album directory's, or else its embedded one, or else a
/// placeholder. While video artwork is on, its album's video cover is over that, if it has one.
#[component]
fn Cover() -> Element {
    let Live { state, .. } = use_context();
    let video_artwork = use_context::<Signal<VideoArtwork>>();
    let state = state.read();
    let track = state.current_track();
    let video = track.filter(|_| video_artwork().is_on()).map(|track| track.album().video_cover());
    let directory = track.and_then(|track| track.album().cover()).cloned();
    let embedded = track.map(|track| ArcPath::from(track.path().as_path()));

    // As a direct flex item, WebKit makes the cover as tall as the whole panel is wide, ignoring
    // its padding. Within a block, it is square.
    rsx! {
        div { class: "cover-frame",
            ArtworkImage {
                path: directory,
                class: "cover",
                fallback: rsx! {
                    ArtworkImage { path: embedded, class: "cover", source: Source::Embedded }
                },
            }
            if let Some(path) = video {
                VideoCover { path, paused: state.paused }
            }
        }
    }
}

/// The current track's title, artist and album, with links to its album artist and album.
#[component]
fn TrackInfo() -> Element {
    let Live { state, .. } = use_context();
    let opener = ViewOpener::use_new();
    let state = state.read();
    let open = |view: View| move |_: MouseEvent| opener.open(view.clone());

    rsx! {
        div { class: "track-info",
            match state.current_track() {
                Some(track) => rsx! {
                    div { class: "title", "{track.title()}" }
                    // Spans rather than buttons, which would be cut off whole where they don't fit.
                    div { class: "detail",
                        span {
                            class: "link",
                            onclick: open(View::Artist(track.artist().dir().clone())),
                            "{track.artist_text()}"
                        }
                        " - "
                        span {
                            class: "link",
                            onclick: open(View::Album(track.album().dir().clone())),
                            "{track.album().title()}"
                        }
                    }
                },
                // The empty line keeps the spacing the same as while a track is current.
                None => rsx! {
                    div { class: "title", "Nothing playing" }
                    div { class: "detail" }
                },
            }
        }
    }
}

/// Previous, play or pause, and next. If `full`, the lyrics button is before them and the settings
/// toggle after, as `side` buttons, which leaves play in the centre.
#[component]
fn Buttons(full: bool, settings_shown: Signal<bool>) -> Element {
    let remote = use_context::<Remote>();
    let Live { state, .. } = use_context();
    let paused = state.read().paused;

    rsx! {
        div { class: "buttons",
            if full {
                LyricsButton {}
            }
            button {
                title: "Previous",
                onclick: move |_| remote.send(Command::Previous),
                ThemeIcon { icon: Icon::SkipBackward }
            }
            button {
                title: if paused { "Play" } else { "Pause" },
                onclick: move |_| remote.send(Command::PlayPause),
                ThemeIcon { icon: if paused { Icon::Play } else { Icon::Pause } }
            }
            button {
                title: "Next",
                onclick: move |_| remote.send(Command::Next),
                ThemeIcon { icon: Icon::SkipForward }
            }
            if full {
                SettingsToggle { shown: settings_shown }
            }
        }
    }
}

/// Opens the lyrics page, synchronised with what is playing.
#[component]
fn LyricsButton() -> Element {
    let opener = ViewOpener::use_new();

    rsx! {
        button {
            class: "side",
            title: "Lyrics",
            onclick: move |_| opener.open(View::Lyrics(LyricsSong::Current)),
            ThemeIcon { icon: Icon::Lyrics }
        }
    }
}

/// Shows or hides the settings.
#[component]
fn SettingsToggle(shown: Signal<bool>) -> Element {
    rsx! {
        button {
            class: if shown() { "side open" } else { "side" },
            title: if shown() { "Hide Settings" } else { "Show Settings" },
            onclick: move |_| shown.toggle(),
            ThemeIcon { icon: Icon::Settings }
        }
    }
}

fn volume_icon(volume: Volume) -> Icon {
    match volume.position() {
        0.0 => Icon::VolumeMuted,
        position if position < 1.0 / 3.0 => Icon::VolumeLow,
        position if position < 2.0 / 3.0 => Icon::VolumeMedium,
        _ => Icon::VolumeHigh,
    }
}

/// A position sought, which is shown until the player has handled the seek, rather than the old
/// position flashing up meanwhile.
#[derive(Clone, Copy, PartialEq)]
struct Sought {
    position: Duration,
    /// The player's count of seeks when it was sought, which changes once it's handled, whether or
    /// not it succeeded.
    seeks: u64,
}

impl Sought {
    /// The position sought, if the player hasn't handled the seek yet.
    fn pending(self, state: &PlayerState) -> Option<Duration> {
        (state.seeks == self.seeks).then_some(self.position)
    }
}

/// The position in the current track, which is only sought once the slider is released. This is
/// the only part that changes as the track plays.
#[component]
fn SeekBar() -> Element {
    let remote = use_context::<Remote>();
    let Live { state, position } = use_context();
    // A position being dragged to.
    let mut dragging = use_signal(|| None::<Duration>);
    let mut sought = use_signal(|| None::<Sought>);

    let length = state.read().current_track().map(|track| *track.duration());
    let pending = sought().and_then(|sought| sought.pending(&state.read()));
    let shown = dragging().or(pending).unwrap_or(position()).min(length.unwrap_or_default());
    // How much of the bar is filled, which the stylesheet draws, as it draws the bar itself.
    let progress = length
        .filter(|length| !length.is_zero())
        .map_or(0.0, |length| shown.as_secs_f64() / length.as_secs_f64());

    rsx! {
        div { class: "seek",
            span { class: "time", {format_time(shown)} }
            input {
                r#type: "range",
                style: "--progress: {progress}",
                min: 0,
                max: millis(length.unwrap_or_default()),
                value: millis(shown),
                disabled: length.is_none(),
                oninput: move |event| dragging.set(parse_millis(&event.value())),
                onchange: move |event| {
                    if let Some(position) = parse_millis(&event.value()) {
                        sought.set(Some(Sought { position, seeks: state.peek().seeks }));
                        remote.send(Command::Seek(position));
                    }
                    dragging.set(None);
                },
            }
            span { class: "time", {format_time(length.unwrap_or_default())} }
        }
    }
}

/// Close Library, Rescan, the video artwork toggle, and the volume slider, labelled by an icon that
/// reflects the volume.
#[component]
fn Settings() -> Element {
    let remote = use_context::<Remote>();
    let Live { state, .. } = use_context();
    let switch = use_context::<LibrarySwitch>();
    let video_artwork = use_context::<Signal<VideoArtwork>>();
    let settings = use_context::<SharedSettings>();
    let notices = use_context::<NoticeList>();
    let volume = state.read().volume;
    let percent = (volume.position() * 100.0).round();

    rsx! {
        div { class: "settings",
            button {
                class: "setting-action",
                title: "Close Library: save the queue, stop playing and choose another library",
                onclick: move |_| switch.close(),
                ThemeIcon { icon: Icon::CloseLibrary }
            }
            // Disabled while a rescan is running.
            button {
                class: "setting-action",
                title: if switch.rescanning() { "Rescanning..." } else { "Rescan: read the library's files again" },
                disabled: switch.rescanning(),
                onclick: move |_| switch.rescan(),
                ThemeIcon { icon: Icon::Reload }
            }
            // Highlighted while it's on.
            button {
                class: if video_artwork().is_on() { "setting-action open" } else { "setting-action" },
                title: "Toggle Video Artwork",
                onclick: move |_| VideoArtwork::toggle(video_artwork, &settings, notices),
                ThemeIcon { icon: Icon::VideoArtwork }
            }
            span { class: "setting-label", title: "Volume", ThemeIcon { icon: volume_icon(volume) } }
            input {
                title: "Volume",
                r#type: "range",
                min: 0,
                max: 100,
                value: percent,
                oninput: move |event| {
                    let volume = event.value().parse().ok().and_then(Volume::from_percent);
                    if let Some(volume) = volume {
                        remote.send(Command::SetVolume(volume));
                    }
                },
            }
            span { class: "percent", "{percent}%" }
        }
    }
}

/// A range input's value, which can't hold a `u128`.
fn millis(time: Duration) -> u64 {
    time.as_millis().try_into().unwrap_or(u64::MAX)
}

fn parse_millis(value: &str) -> Option<Duration> {
    value.parse().ok().map(Duration::from_millis)
}
