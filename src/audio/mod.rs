mod rodio_output;

use std::{fs, io, path::Path, sync::Arc, time::Duration};

use derive_more::{Display, Error};

pub use rodio_output::RodioOutput;

use crate::model::TrackPath;

/// An audio file, held in memory so that it doesn't change while it plays.
#[derive(Debug, Clone)]
pub struct Audio {
    bytes: Arc<[u8]>,
    extension: String,
}

impl Audio {
    pub fn load(root: &Path, track: &TrackPath) -> io::Result<Self> {
        let path = root.join(track.as_path());
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default();
        Ok(Audio { bytes: fs::read(&path)?.into(), extension: extension.to_owned() })
    }

    #[cfg(test)]
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// A position on a volume control, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Volume(f64);

impl Volume {
    /// Leaves samples unchanged.
    pub const FULL: Volume = Volume(1.0);

    /// Limits a position to the valid range, with NaN as silence.
    pub fn new(position: f64) -> Self {
        Volume(if position.is_nan() { 0.0 } else { position.clamp(0.0, 1.0) })
    }

    pub fn from_percent(percent: u8) -> Option<Self> {
        (percent <= 100).then(|| Self::new(f64::from(percent) / 100.0))
    }

    pub fn position(self) -> f64 {
        self.0
    }

    /// What samples are multiplied by. This is cubic, because loudness is perceived roughly
    /// logarithmically, so a linear control changes little until it is nearly silent.
    pub fn multiplier(self) -> f32 {
        self.0.powi(3) as f32
    }
}

impl Default for Volume {
    fn default() -> Self {
        Self::FULL
    }
}

/// Identifies a piece of audio that was given to an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    /// Its first sample was played.
    Started(SourceId),
    /// Its last sample was played. The next, if any, starts immediately after.
    Ended(SourceId),
    /// Something went wrong with the device.
    Failed(String),
    /// The device went away, such as when the system moved audio to another, so the output must be
    /// reopened. What was playing has stopped.
    Lost(String),
}

/// Receives events on whichever thread they happen.
pub type AudioEvents = Arc<dyn Fn(AudioEvent) + Send + Sync>;

#[derive(Debug, Display, Error)]
pub enum OutputError {
    #[display("can't open the audio device: {_0}")]
    Device(#[error(not(source))] String),
    #[display("can't decode the file: {_0}")]
    Decode(#[error(not(source))] String),
}

/// Plays one piece of audio at a time, with the next following it without a gap.
pub trait Output {
    /// Replaces whatever is playing, including what was next, at a position within the audio. If
    /// this fails, they continue instead.
    fn start(
        &mut self,
        audio: &Audio,
        position: Duration,
        paused: bool,
    ) -> Result<SourceId, OutputError>;

    /// Sets what follows the current audio. There must not be a next already.
    fn set_next(&mut self, audio: &Audio) -> Result<SourceId, OutputError>;

    /// Withdraws what is next, returning whether it did so before it started.
    fn take_next(&mut self) -> bool;

    fn set_paused(&mut self, paused: bool);

    /// Applies to whatever is playing, and whatever is played later.
    fn set_volume(&mut self, volume: Volume);

    fn stop(&mut self);

    /// Opens the default device again, after it was lost, stopping whatever was playing. The volume
    /// is kept.
    fn reopen(&mut self) -> Result<(), OutputError>;

    /// Stops whatever is playing and closes the device, until audio next starts.
    fn release(&mut self);

    /// The position within whichever audio is playing.
    fn position(&self) -> Duration;
}
