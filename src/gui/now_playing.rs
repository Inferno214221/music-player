use std::time::Duration;

use dioxus::prelude::*;

use super::{Live, Remote, artwork::ArtworkImage, format_time, icons::{Icon, ThemeIcon}};
use crate::{audio::Volume, player::Command};

/// The current track and its controls, at the top of the sidebar. While the queue is expanded, it
/// is a single row, without the stop and volume buttons, seek bar or volume slider.
#[component]
pub(super) fn NowPlaying(queue_expanded: bool) -> Element {
    let volume_shown = use_signal(|| false);

    rsx! {
        section { class: "now-playing",
            Cover {}
            TrackInfo {}
            Buttons { full: !queue_expanded, volume_shown }
            if !queue_expanded {
                if volume_shown() {
                    VolumeSlider {}
                }
                SeekBar {}
            }
        }
    }
}

/// The cover of the current track's album.
#[component]
fn Cover() -> Element {
    let Live { state, .. } = use_context();
    let path = state.read()
        .current_track()
        .and_then(|track| track.album().cover())
        .map(|cover| cover.to_path_buf());

    // As a direct flex item, WebKit makes the cover as tall as the whole panel is wide, ignoring
    // its padding. Within a block, it is square.
    rsx! {
        div { class: "cover-frame",
            ArtworkImage { path, class: "cover" }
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

/// Previous, play or pause, and next. If `full`, the volume toggle is before them and stop after,
/// to balance the row.
#[component]
fn Buttons(full: bool, volume_shown: Signal<bool>) -> Element {
    let remote = use_context::<Remote>();
    let Live { state, .. } = use_context();
    let paused = state.read().paused;

    rsx! {
        div { class: "buttons",
            if full {
                VolumeToggle { shown: volume_shown }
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
                button {
                    title: "Stop",
                    onclick: move |_| remote.send(Command::Stop),
                    ThemeIcon { icon: Icon::Stop }
                }
            }
        }
    }
}

/// Shows or hides the volume slider. Its icon reflects the volume.
#[component]
fn VolumeToggle(shown: Signal<bool>) -> Element {
    let Live { state, .. } = use_context();
    let icon = volume_icon(state.read().volume);

    rsx! {
        button {
            class: if shown() { "open" },
            title: if shown() { "Hide Volume" } else { "Show Volume" },
            onclick: move |_| shown.toggle(),
            ThemeIcon { icon }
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

/// The position in the current track, which is only sought once the slider is released. This is
/// the only part that changes as the track plays.
#[component]
fn SeekBar() -> Element {
    let remote = use_context::<Remote>();
    let Live { state, position } = use_context();
    // A position being dragged to.
    let mut dragging = use_signal(|| None::<Duration>);

    let length = state.read().current_track().map(|track| *track.duration());
    let shown = dragging().unwrap_or(position()).min(length.unwrap_or_default());

    rsx! {
        div { class: "seek",
            span { class: "time", {format_time(shown)} }
            input {
                r#type: "range",
                min: 0,
                max: millis(length.unwrap_or_default()),
                value: millis(shown),
                disabled: length.is_none(),
                oninput: move |event| dragging.set(parse_millis(&event.value())),
                onchange: move |event| {
                    if let Some(position) = parse_millis(&event.value()) {
                        remote.send(Command::Seek(position));
                    }
                    dragging.set(None);
                },
            }
            span { class: "time", {format_time(length.unwrap_or_default())} }
        }
    }
}

#[component]
fn VolumeSlider() -> Element {
    let remote = use_context::<Remote>();
    let Live { state, .. } = use_context();
    let volume = (state.read().volume.position() * 100.0).round();

    rsx! {
        div { class: "volume",
            input {
                title: "Volume",
                r#type: "range",
                min: 0,
                max: 100,
                value: volume,
                oninput: move |event| {
                    let volume = event.value().parse().ok().and_then(Volume::from_percent);
                    if let Some(volume) = volume {
                        remote.send(Command::SetVolume(volume));
                    }
                },
            }
            span { class: "percent", "{volume}%" }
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
