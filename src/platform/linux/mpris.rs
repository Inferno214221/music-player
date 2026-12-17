//! Media keys and other desktop controls, through MPRIS.

use std::{sync::Mutex, time::{Duration, Instant}};

use mpris_server::{LoopStatus, Metadata, PlaybackRate, PlaybackStatus, PlayerInterface, Property, RootInterface, Server, Signal, Time, TrackId, zbus::{Result, fdo}};
use tokio::sync::{mpsc, watch};

use crate::{
    artwork::{CoverCache, CoverCandidates, CoverSource},
    audio::Volume,
    platform::{AppRequest, MediaControls},
    player::{Command, Commands, Player, PlayerState},
};

/// Serves the controls of a player on D-Bus, whichever library it has open.
pub struct Mpris {
    server: Server<Remote>,
    state: watch::Receiver<PlayerState>,
    position: watch::Receiver<Duration>,
    cover_source: watch::Receiver<CoverSource>,
    covers: CoverCache,
    /// The URL of the current track's cover, which is worked out here, as an embedded one must be
    /// written to a file first.
    art_url: watch::Sender<Option<String>>,
}

struct Remote {
    commands: Commands,
    state: watch::Receiver<PlayerState>,
    position: watch::Receiver<Duration>,
    art_url: watch::Receiver<Option<String>>,
    requests: mpsc::UnboundedSender<AppRequest>,
    double_stop: DoubleStop,
}

/// Notices two Stops in quick succession, such as a double press of a media key, which quits.
#[derive(Default)]
struct DoubleStop {
    /// When the last Stop that wasn't the second of a pair arrived.
    last: Mutex<Option<Instant>>,
}

impl DoubleStop {
    const WINDOW: Duration = Duration::from_millis(500);

    /// Records a Stop, returning whether it is the second of a pair.
    fn press(&self) -> bool {
        let now = Instant::now();
        let mut last = self.last.lock().expect("an earlier Stop panicked");
        let double = last.is_some_and(|last| now.duration_since(last) <= Self::WINDOW);
        // A third Stop starts a new pair, rather than quitting again.
        *last = (!double).then_some(now);
        double
    }
}

impl Mpris {
    const BUS_NAME_SUFFIX: &str = "music_player";

    /// Works out the URL of the first of `candidates` that there is, on a blocking thread.
    async fn find_art_url(&self, candidates: Option<CoverCandidates>) -> Option<String> {
        let (candidates, covers) = (candidates?, self.covers.clone());
        tokio::task::spawn_blocking(move || covers.url(&candidates)).await.ok().flatten()
    }
}

impl MediaControls for Mpris {
    type Error = mpris_server::zbus::Error;

    /// Connects to D-Bus.
    async fn connect(
        player: &Player,
        cover_source: watch::Receiver<CoverSource>,
        covers: CoverCache,
        requests: mpsc::UnboundedSender<AppRequest>,
    ) -> Result<Self> {
        let (state, position) = (player.state(), player.position());
        let art_url = watch::Sender::new(None);
        let server = Server::new(Self::BUS_NAME_SUFFIX, Remote {
            commands: player.commands().clone(),
            state: state.clone(),
            position: position.clone(),
            art_url: art_url.subscribe(),
            requests,
            double_stop: DoubleStop::default(),
        }).await?;
        Ok(Mpris { server, state, position, cover_source, covers, art_url })
    }

    async fn run(mut self) -> Result<()> {
        let published = self.state.borrow_and_update().clone();
        let mut candidates = self.cover_source.borrow_and_update().candidates_for(&published);
        self.art_url.send_replace(self.find_art_url(candidates.clone()).await);
        let mut status = published.playback_status();
        let mut metadata = published.metadata(self.art_url.borrow().as_deref());
        let mut volume = published.volume;
        let mut seeks = published.seeks;

        loop {
            tokio::select! {
                changed = self.state.changed() => if changed.is_err() { break },
                changed = self.cover_source.changed() => if changed.is_err() { break },
            }
            let current = self.state.borrow_and_update().clone();
            // Only worked out again when it could have changed, as an embedded one is written.
            let now = self.cover_source.borrow_and_update().candidates_for(&current);
            if now != candidates {
                candidates = now.clone();
                self.art_url.send_replace(self.find_art_url(now).await);
            }
            let mut properties = Vec::new();
            let new_status = current.playback_status();
            if new_status != status {
                status = new_status;
                properties.push(Property::PlaybackStatus(new_status));
            }
            let new_metadata = current.metadata(self.art_url.borrow().as_deref());
            if new_metadata != metadata {
                metadata = new_metadata.clone();
                properties.push(Property::Metadata(new_metadata));
            }
            if current.volume != volume {
                volume = current.volume;
                properties.push(Property::Volume(volume.position()));
            }
            if !properties.is_empty() {
                self.server.properties_changed(properties).await?;
            }
            if current.seeks != seeks {
                seeks = current.seeks;
                let position = as_time(*self.position.borrow());
                self.server.emit(Signal::Seeked { position }).await?;
            }
        }
        self.server.release_bus_name().await?;
        Ok(())
    }
}

fn as_time(duration: Duration) -> Time {
    Time::from_micros(duration.as_micros().try_into().unwrap_or(i64::MAX))
}

fn as_duration(time: Time) -> Duration {
    Duration::from_micros(time.as_micros().try_into().unwrap_or(0))
}

impl PlayerState {
    fn playback_status(&self) -> PlaybackStatus {
        match (self.current_track(), self.paused) {
            (None, _) => PlaybackStatus::Stopped,
            (Some(_), true) => PlaybackStatus::Paused,
            (Some(_), false) => PlaybackStatus::Playing,
        }
    }

    /// Identifies the current place in the queue, rather than its track, which can be repeated.
    fn track_id(&self) -> TrackId {
        match self.queue.current_entry() {
            Some(entry) => {
                let path = format!("/music_player/entry/{}/{}", entry.id().number(), entry.cursor());
                TrackId::try_from(path).expect("numbers are valid in an object path")
            },
            None => TrackId::NO_TRACK,
        }
    }

    /// Its current track's details, with its cover at `art_url`.
    fn metadata(&self, art_url: Option<&str>) -> Metadata {
        let mut metadata = Metadata::new();
        let Some(track) = self.current_track() else { return metadata };
        metadata.set_trackid(Some(self.track_id()));
        metadata.set_title(Some(track.title().as_str()));
        metadata.set_artist(Some([track.artist_text().as_str()]));
        metadata.set_album(Some(track.album().title().as_str()));
        metadata.set_album_artist(Some([track.artist().name().as_str()]));
        metadata.set_art_url(art_url);
        metadata.set_length(Some(as_time(*track.duration())));
        metadata.set_track_number(track.track_number().map(i32::from));
        metadata.set_disc_number(track.disc_number().map(i32::from));
        metadata
    }
}

impl Remote {
    fn send(&self, command: Command) -> fdo::Result<()> {
        self.commands.send(command).map_err(|error| fdo::Error::Failed(error.to_string()))
    }

    fn request(&self, request: AppRequest) -> fdo::Result<()> {
        self.requests.send(request).map_err(|_| fdo::Error::Failed("the app is exiting".to_owned()))
    }

    fn unsupported<T>() -> fdo::Result<T> {
        Err(fdo::Error::NotSupported("not supported".to_owned()))
    }

    fn current_duration(&self) -> Option<Duration> {
        self.state.borrow().current_track().map(|track| *track.duration())
    }
}

impl RootInterface for Remote {
    async fn raise(&self) -> fdo::Result<()> {
        self.request(AppRequest::RaiseWindow)
    }

    async fn quit(&self) -> fdo::Result<()> {
        self.request(AppRequest::Quit)
    }

    async fn can_quit(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn set_fullscreen(&self, _: bool) -> Result<()> {
        Ok(())
    }

    async fn can_set_fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn can_raise(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn has_track_list(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn identity(&self) -> fdo::Result<String> {
        Ok("Music Player".to_owned())
    }

    async fn desktop_entry(&self) -> fdo::Result<String> {
        Ok(String::new())
    }

    async fn supported_uri_schemes(&self) -> fdo::Result<Vec<String>> {
        Ok(Vec::new())
    }

    async fn supported_mime_types(&self) -> fdo::Result<Vec<String>> {
        Ok(Vec::new())
    }
}

impl PlayerInterface for Remote {
    async fn next(&self) -> fdo::Result<()> {
        self.send(Command::Next)
    }

    async fn previous(&self) -> fdo::Result<()> {
        self.send(Command::Previous)
    }

    async fn pause(&self) -> fdo::Result<()> {
        self.send(Command::Pause)
    }

    async fn play_pause(&self) -> fdo::Result<()> {
        self.send(Command::PlayPause)
    }

    /// Stops, or quits if the last Stop was just before. The first of a pair has already stopped.
    async fn stop(&self) -> fdo::Result<()> {
        if self.double_stop.press() {
            self.request(AppRequest::Quit)
        } else {
            self.send(Command::Stop)
        }
    }

    async fn play(&self) -> fdo::Result<()> {
        self.send(Command::Play)
    }

    /// Moves by an offset. MPRIS asks for seeking past the end to act like `next`.
    async fn seek(&self, offset: Time) -> fdo::Result<()> {
        let Some(duration) = self.current_duration() else { return Ok(()) };
        let position = as_time(*self.position.borrow()).saturating_add(offset);
        if position > as_time(duration) {
            self.send(Command::Next)
        } else {
            self.send(Command::Seek(as_duration(position)))
        }
    }

    /// MPRIS asks for this to be ignored for another track, or outside of the current one.
    async fn set_position(&self, track: TrackId, position: Time) -> fdo::Result<()> {
        let is_current = self.state.borrow().track_id() == track;
        let in_range = self.current_duration().is_some_and(|duration| {
            !position.is_negative() && position <= as_time(duration)
        });
        if is_current && in_range {
            self.send(Command::Seek(as_duration(position)))?;
        }
        Ok(())
    }

    async fn open_uri(&self, _: String) -> fdo::Result<()> {
        Self::unsupported()
    }

    async fn playback_status(&self) -> fdo::Result<PlaybackStatus> {
        Ok(self.state.borrow().playback_status())
    }

    async fn loop_status(&self) -> fdo::Result<LoopStatus> {
        Ok(LoopStatus::None)
    }

    async fn set_loop_status(&self, _: LoopStatus) -> Result<()> {
        Ok(())
    }

    async fn rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(1.0)
    }

    async fn set_rate(&self, _: PlaybackRate) -> Result<()> {
        Ok(())
    }

    async fn shuffle(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn set_shuffle(&self, _: bool) -> Result<()> {
        Ok(())
    }

    async fn metadata(&self) -> fdo::Result<Metadata> {
        Ok(self.state.borrow().metadata(self.art_url.borrow().as_deref()))
    }

    async fn volume(&self) -> fdo::Result<f64> {
        Ok(self.state.borrow().volume.position())
    }

    async fn set_volume(&self, volume: f64) -> Result<()> {
        Ok(self.send(Command::SetVolume(Volume::new(volume)))?)
    }

    async fn position(&self) -> fdo::Result<Time> {
        Ok(as_time(*self.position.borrow()))
    }

    async fn minimum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(1.0)
    }

    async fn maximum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(1.0)
    }

    async fn can_go_next(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn can_go_previous(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn can_play(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn can_pause(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn can_seek(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn can_control(&self) -> fdo::Result<bool> {
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::DoubleStop;

    #[test]
    fn a_second_stop_soon_after_quits_and_a_third_starts_again() {
        let double_stop = DoubleStop::default();
        assert!(!double_stop.press());
        assert!(double_stop.press());
        assert!(!double_stop.press());
    }

    #[test]
    fn stops_further_apart_are_separate() {
        let double_stop = DoubleStop::default();
        let earlier = Instant::now() - DoubleStop::WINDOW - Duration::from_millis(1);
        *double_stop.last.lock().unwrap() = Some(earlier);
        assert!(!double_stop.press());
    }
}
