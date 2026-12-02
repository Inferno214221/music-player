use std::time::Duration;

use dioxus::prelude::*;

use super::{Live, Remote, format_time};
use crate::{audio::Volume, player::Command};

/// The current track, with controls for playback, position and volume.
#[component]
pub(super) fn Transport() -> Element {
    let remote = use_context::<Remote>();
    let Live { state, position } = use_context();
    // A position being dragged to, which is only sought once it is released.
    let mut dragging = use_signal(|| None::<Duration>);

    let state = state.read();
    let track = state.current_track();
    let length = track.map(|track| *track.duration()).unwrap_or_default();
    let shown = dragging().unwrap_or(position()).min(length);
    let volume = (state.volume.position() * 100.0).round();

    rsx! {
        footer { class: "transport",
            div { class: "track-info",
                match track {
                    Some(track) => rsx! {
                        div { class: "title", "{track.title()}" }
                        div { class: "detail", "{track.artist_text()} — {track.album().title()}" }
                    },
                    None => rsx! {
                        div { class: "title", "Nothing playing" }
                    },
                }
            }
            div { class: "controls",
                div { class: "buttons",
                    button { title: "Previous", onclick: move |_| remote.send(Command::Previous), "⏮" }
                    button {
                        title: if state.paused { "Play" } else { "Pause" },
                        onclick: move |_| remote.send(Command::PlayPause),
                        if state.paused { "▶" } else { "⏸" }
                    }
                    button { title: "Stop", onclick: move |_| remote.send(Command::Stop), "⏹" }
                    button { title: "Next", onclick: move |_| remote.send(Command::Next), "⏭" }
                }
                div { class: "seek",
                    span { class: "time", {format_time(shown)} }
                    input {
                        r#type: "range",
                        min: 0,
                        max: millis(length),
                        value: millis(shown),
                        disabled: track.is_none(),
                        oninput: move |event| dragging.set(parse_millis(&event.value())),
                        onchange: move |event| {
                            if let Some(position) = parse_millis(&event.value()) {
                                remote.send(Command::Seek(position));
                            }
                            dragging.set(None);
                        },
                    }
                    span { class: "time", {format_time(length)} }
                }
            }
            div { class: "volume",
                span { title: "Volume", "🔊" }
                input {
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
}

/// A range input's value, which can't hold a `u128`.
fn millis(time: Duration) -> u64 {
    time.as_millis().try_into().unwrap_or(u64::MAX)
}

fn parse_millis(value: &str) -> Option<Duration> {
    value.parse().ok().map(Duration::from_millis)
}
