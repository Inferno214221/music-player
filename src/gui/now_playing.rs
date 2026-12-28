use std::time::Duration;

use dioxus::prelude::*;

use super::{
    Live,
    Remote,
    artwork::{ArtworkImage, Source},
    cover_choice::CoverChoice,
    format_time,
    icons::{Icon, ThemeIcon},
    library::{LibrarySwitch, SharedSettings},
    navigation::{LyricsSong, Navigator, View},
    notices::NoticeList,
};
use crate::{artwork::CoverSource, audio::Volume, player::{Command, PlayerState}};

/// The current track and its controls, at the top of the sidebar. While the queue is expanded, it
/// is a single row, without the stop and settings buttons, seek bar or settings.
#[component]
pub(super) fn NowPlaying(queue_expanded: bool) -> Element {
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

/// The current track's cover: the chosen one of its album directory's and its embedded one, or else
/// the other, or else a placeholder.
#[component]
fn Cover() -> Element {
    let Live { state, .. } = use_context();
    let source = use_context::<CoverChoice>().use_current();
    let state = state.read();
    let track = state.current_track();
    let directory = track.and_then(|track| track.album().cover()).map(|cover| cover.to_path_buf());
    let embedded = track.map(|track| track.path().as_path().to_path_buf());
    let directory_image = |fallback| rsx! {
        ArtworkImage { path: directory.clone(), class: "cover", fallback }
    };
    let embedded_image = |fallback| rsx! {
        ArtworkImage { path: embedded.clone(), class: "cover", source: Source::Embedded, fallback }
    };

    // As a direct flex item, WebKit makes the cover as tall as the whole panel is wide, ignoring
    // its padding. Within a block, it is square.
    rsx! {
        div { class: "cover-frame",
            match source() {
                CoverSource::Directory => directory_image(Some(embedded_image(None))),
                CoverSource::Embedded => embedded_image(Some(directory_image(None))),
            }
        }
    }
}

#[component]
fn TrackInfo() -> Element {
    let Live { state, .. } = use_context();
    let state = state.read();

    rsx! {
        div { class: "track-info",
            match state.current_track() {
                Some(track) => rsx! {
                    div { class: "title", "{track.title()}" }
                    div { class: "detail", "{track.artist_text()} - {track.album().title()}" }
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

/// Previous, play or pause, and next. If `full`, stop is before them, and the lyrics button and
/// settings toggle after, as `side` buttons. The stylesheet balances the row.
#[component]
fn Buttons(full: bool, settings_shown: Signal<bool>) -> Element {
    let remote = use_context::<Remote>();
    let Live { state, .. } = use_context();
    let paused = state.read().paused;

    rsx! {
        div { class: "buttons",
            if full {
                button {
                    class: "side",
                    title: "Stop",
                    onclick: move |_| remote.send(Command::Stop),
                    ThemeIcon { icon: Icon::Stop }
                }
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
                LyricsButton {}
                SettingsToggle { shown: settings_shown }
            }
        }
    }
}

/// Opens the lyrics page, synchronised with what is playing. On phones, that also shows the content
/// area's pane.
#[component]
fn LyricsButton() -> Element {
    let navigator = use_context::<Navigator>();
    #[cfg(not(desktop))]
    let panes = use_context::<super::panes::Panes>();

    rsx! {
        button {
            class: "side",
            title: "Lyrics",
            onclick: move |_| {
                navigator.open(View::Lyrics(LyricsSong::Current));
                #[cfg(not(desktop))]
                panes.show_content();
            },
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

/// Close Library, Rescan, the cover toggle, and the volume slider, labelled by an icon that reflects
/// the volume.
#[component]
fn Settings() -> Element {
    let remote = use_context::<Remote>();
    let Live { state, .. } = use_context();
    let cover_choice = use_context::<CoverChoice>();
    let source = cover_choice.use_current();
    let settings = use_context::<SharedSettings>();
    let notices = use_context::<NoticeList>();
    let switch = use_context::<LibrarySwitch>();
    let volume = state.read().volume;
    let percent = (volume.position() * 100.0).round();
    let embedded = source() == CoverSource::Embedded;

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
            // Highlighted while the embedded cover is chosen.
            button {
                class: if embedded { "setting-toggle open" } else { "setting-toggle" },
                title: if embedded { "Show Album Cover" } else { "Show Embedded Cover" },
                onclick: move |_| cover_choice.toggle(settings.clone(), notices),
                ThemeIcon { icon: Icon::Cover }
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
