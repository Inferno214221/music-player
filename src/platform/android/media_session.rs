//! Media controls through Android's MediaSession, in the foreground service that keeps the app
//! playing in the background, with its media notification.

use std::time::Duration;

use tokio::sync::{mpsc, watch};

use super::bridge::{self, MediaAction, NowPlaying};
use crate::{
    artwork::{CoverCache, CoverCandidates, CoverSource},
    model::ArcStr,
    platform::{AppRequest, MediaControls},
    player::{Command, Commands, Player, PlayerState},
};

/// Shows the player in the media notification, and controls it through the MediaSession.
pub struct MediaSession {
    commands: Commands,
    state: watch::Receiver<PlayerState>,
    position: watch::Receiver<Duration>,
    cover_source: watch::Receiver<CoverSource>,
    actions: mpsc::UnboundedReceiver<MediaAction>,
}

/// What the notification shows of the player, other than the position, which the MediaSession
/// works out itself while playing.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    track: Option<TrackText>,
    paused: bool,
    /// Changes whenever the position jumps, which the MediaSession must be told.
    seeks: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct TrackText {
    title: ArcStr,
    artist: ArcStr,
    album: ArcStr,
    duration: Duration,
}

impl Shown {
    fn of(state: &PlayerState) -> Self {
        Shown {
            track: state.current_track().map(|track| TrackText {
                title: track.title().clone(),
                artist: track.artist_text().clone(),
                album: track.album().title().clone(),
                duration: *track.duration(),
            }),
            paused: state.paused,
            seeks: state.seeks,
        }
    }

    /// Shows it, or stops the service without a track.
    fn show(&self, position: Duration) -> Result<(), String> {
        let playing = self.track.as_ref().map(|track| NowPlaying {
            title: &track.title,
            artist: &track.artist,
            album: &track.album,
            duration: track.duration,
            position,
            playing: !self.paused,
        });
        bridge::show(playing.as_ref())
    }
}

impl MediaSession {
    fn command(&self, action: MediaAction) {
        let command = match action {
            MediaAction::Play => Command::Play,
            MediaAction::Pause => Command::Pause,
            MediaAction::Next => Command::Next,
            MediaAction::Previous => Command::Previous,
            MediaAction::Stop => Command::Stop,
            MediaAction::Seek(position) => Command::Seek(position),
        };
        // The core only stops as the app exits.
        let _ = self.commands.send(command);
    }

    /// The bytes of the first of `candidates` that can be read, on a blocking thread.
    async fn cover(candidates: Option<CoverCandidates>) -> Option<Vec<u8>> {
        let candidates = candidates?;
        tokio::task::spawn_blocking(move || {
            candidates.files.iter().find_map(|candidate| candidate.read(&candidates.root))
        }).await.ok().flatten()
    }
}

impl MediaControls for MediaSession {
    type Error = String;

    /// The covers are read where they are, as Android takes an image rather than a file. Android
    /// asks nothing else of the app.
    async fn connect(
        player: &Player,
        cover_source: watch::Receiver<CoverSource>,
        _: CoverCache,
        _: mpsc::UnboundedSender<AppRequest>,
    ) -> Result<Self, String> {
        Ok(MediaSession {
            commands: player.commands().clone(),
            state: player.state(),
            position: player.position(),
            cover_source,
            actions: bridge::media_actions(),
        })
    }

    async fn run(mut self) -> Result<(), String> {
        let mut shown = None;
        let mut candidates = None;
        let mut first = true;
        loop {
            let current = self.state.borrow_and_update().clone();
            let now = self.cover_source.borrow_and_update().candidates_for(&current);
            // Only read again when it could have changed.
            if first || now != candidates {
                candidates = now.clone();
                bridge::show_cover(Self::cover(now).await.as_deref())?;
            }
            let now = Shown::of(&current);
            if shown.as_ref() != Some(&now) {
                now.show(*self.position.borrow())?;
                shown = Some(now);
            }
            first = false;

            tokio::select! {
                changed = self.state.changed() => if changed.is_err() { break },
                changed = self.cover_source.changed() => if changed.is_err() { break },
                Some(action) = self.actions.recv() => self.command(action),
            }
        }
        bridge::show(None)
    }
}
