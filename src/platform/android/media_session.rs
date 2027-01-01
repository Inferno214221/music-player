//! Media controls through Android's MediaSession, in the foreground service that keeps the app
//! playing in the background, with its media notification.

use std::{sync::Arc, time::Duration};

use tokio::sync::{mpsc, watch};

use super::bridge::{self, MediaAction, NowPlaying};
use crate::{
    artwork::{CoverCache, CurrentCover},
    platform::{AppRequest, MediaControls},
    player::{Command, Commands, Player, PlayerState},
};

/// Shows the player in the media notification, and controls it through the MediaSession.
pub struct MediaSession {
    commands: Commands,
    state: watch::Receiver<PlayerState>,
    position: watch::Receiver<Duration>,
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
    title: Arc<str>,
    artist: Arc<str>,
    album: Arc<str>,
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

    /// The bytes of `cover`, if it can be read, on a blocking thread.
    async fn read(cover: Option<CurrentCover>) -> Option<Vec<u8>> {
        let cover = cover?;
        tokio::task::spawn_blocking(move || cover.read()).await.ok().flatten()
    }
}

impl MediaControls for MediaSession {
    type Error = String;

    /// The covers are read where they are, as Android takes an image rather than a file. Android
    /// asks nothing else of the app.
    async fn connect(
        player: &Player,
        _: CoverCache,
        _: mpsc::UnboundedSender<AppRequest>,
    ) -> Result<Self, String> {
        Ok(MediaSession {
            commands: player.commands().clone(),
            state: player.state(),
            position: player.position(),
            actions: bridge::media_actions(),
        })
    }

    async fn run(mut self) -> Result<(), String> {
        let mut shown = None;
        let mut cover = None;
        let mut first = true;
        loop {
            let current = self.state.borrow_and_update().clone();
            let now = CurrentCover::of(&current);
            // Only read again when it could have changed.
            if first || now != cover {
                cover = now.clone();
                bridge::show_cover(Self::read(now).await.as_deref())?;
            }
            let now = Shown::of(&current);
            if shown.as_ref() != Some(&now) {
                now.show(*self.position.borrow())?;
                shown = Some(now);
            }
            first = false;

            tokio::select! {
                changed = self.state.changed() => if changed.is_err() { break },
                Some(action) = self.actions.recv() => self.command(action),
            }
        }
        bridge::show(None)
    }
}
