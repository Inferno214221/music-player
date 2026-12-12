use std::{error::Error, io::Cursor, mem, sync::{Arc, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering}}, time::Duration};

use rodio::{ChannelCount, CpalErrorKind, Decoder, DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink, Sample, SampleRate, Source, mixer::Mixer, nz, queue::{self, SourcesQueueInput, SourcesQueueOutput}, source::{SeekError, UniformSourceIterator}};

use super::{Audio, AudioEvent, AudioEvents, Output, OutputError, SourceId, Volume};

const CHANNELS: ChannelCount = nz!(2);
/// The CD rate. Audio at other rates is resampled.
const RATE: SampleRate = nz!(44100);

/// An output that uses rodio.
pub struct RodioOutput {
    mixer: Mixer,
    events: AudioEvents,
    session: Option<Session>,
    volume: Arc<SharedVolume>,
    next_id: u64,
    /// Keeps the device open.
    _device: Option<MixerDeviceSink>,
    /// Whether the device was released, or lost and couldn't be reopened, so that it's opened
    /// again when audio next starts.
    closed: bool,
}

/// A sequence of audio without gaps.
struct Session {
    queue: Arc<SourcesQueueInput>,
    controls: Arc<Controls>,
}

/// Shared with the audio thread.
struct Controls {
    paused: AtomicBool,
    stopped: AtomicBool,
    /// How many frames of the current audio come before the one playing.
    frames: AtomicU64,
}

/// Shared with the audio thread, by every session. Holds the bits of the multiplier.
struct SharedVolume(AtomicU32);

impl SharedVolume {
    fn new(volume: Volume) -> Self {
        SharedVolume(AtomicU32::new(volume.multiplier().to_bits()))
    }

    fn set(&self, volume: Volume) {
        self.0.store(volume.multiplier().to_bits(), Ordering::Relaxed);
    }

    fn multiplier(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.controls.stopped.store(true, Ordering::Relaxed);
    }
}

impl RodioOutput {
    /// Opens the default device, which is PipeWire's while it's running, with rodio's default
    /// buffer of about 50 ms.
    pub fn open(events: AudioEvents) -> Result<Self, OutputError> {
        let sink = Self::open_device(&events)?;
        let mut output = Self::with_mixer(sink.mixer().clone(), events);
        output._device = Some(sink);
        Ok(output)
    }

    fn open_device(events: &AudioEvents) -> Result<MixerDeviceSink, OutputError> {
        let on_error = Arc::clone(events);
        let device_error = |error: DeviceSinkError| OutputError::Device(describe(&error));
        let mut sink = DeviceSinkBuilder::from_default_device()
            .map_err(device_error)?
            .with_channels(CHANNELS)
            .with_sample_rate(RATE)
            .with_error_callback(move |error| {
                let event = match error.kind() {
                    // Underruns and overruns are brief glitches, which are only worth telling the
                    // user about while developing.
                    CpalErrorKind::Xrun if cfg!(not(debug_assertions)) => return,
                    // Such as when Android moves audio to Bluetooth headphones, which AAudio
                    // doesn't follow.
                    CpalErrorKind::DeviceNotAvailable | CpalErrorKind::StreamInvalidated => {
                        AudioEvent::Lost(describe(&error))
                    },
                    _ => AudioEvent::Failed(describe(&error)),
                };
                on_error(event);
            })
            .open_stream()
            .map_err(device_error)?;
        sink.log_on_drop(false);
        Ok(sink)
    }

    fn with_mixer(mixer: Mixer, events: AudioEvents) -> Self {
        let volume = Arc::new(SharedVolume::new(Volume::FULL));
        RodioOutput { mixer, events, session: None, volume, next_id: 0, _device: None, closed: false }
    }

    fn source(
        &mut self,
        audio: &Audio,
        position: Duration,
        controls: &Arc<Controls>,
    ) -> Result<Tracked, OutputError> {
        let mut decoder = Decoder::builder()
            .with_data(Cursor::new(Arc::clone(&audio.bytes)))
            .with_byte_len(audio.bytes.len() as u64)
            .with_hint(&audio.extension)
            .with_gapless(true)
            .build()
            .map_err(|error| OutputError::Decode(error.to_string()))?;
        if position > Duration::ZERO {
            decoder.try_seek(position).map_err(|error| OutputError::Decode(error.to_string()))?;
        }

        let id = SourceId(self.next_id);
        self.next_id += 1;
        let frames = position.as_nanos() * u128::from(RATE.get()) / 1_000_000_000;
        Ok(Tracked {
            source: UniformSourceIterator::new(Continuous(decoder), CHANNELS, RATE),
            id,
            controls: Arc::clone(controls),
            events: Arc::clone(&self.events),
            first_frame: frames.try_into().unwrap_or(u64::MAX),
            samples: 0,
            state: TrackedState::Waiting,
        })
    }
}

impl Output for RodioOutput {
    fn start(
        &mut self,
        audio: &Audio,
        position: Duration,
        paused: bool,
    ) -> Result<SourceId, OutputError> {
        if self.closed {
            self.reopen()?;
        }
        let controls = Arc::new(Controls {
            paused: AtomicBool::new(paused),
            stopped: AtomicBool::new(false),
            frames: AtomicU64::new(0),
        });
        let source = self.source(audio, position, &controls)?;
        let id = source.id;
        controls.frames.store(source.first_frame, Ordering::Relaxed);
        // Only now that nothing else can fail.
        self.stop();

        // Silent rather than finished while empty, so that audio can still follow later.
        let (queue, output) = queue::queue(true);
        // Must come before the mixer sees the queue, which would otherwise have no format.
        queue.append(source);
        self.mixer.add(SessionSource {
            queue: output,
            controls: Arc::clone(&controls),
            volume: Arc::clone(&self.volume),
            mid_frame: false,
            silent: false,
            multiplier: 1.0,
        });
        self.session = Some(Session { queue, controls });
        Ok(id)
    }

    fn set_next(&mut self, audio: &Audio) -> Result<SourceId, OutputError> {
        let Some(controls) = self.session.as_ref().map(|session| Arc::clone(&session.controls))
        else {
            return self.start(audio, Duration::ZERO, false);
        };
        let source = self.source(audio, Duration::ZERO, &controls)?;
        let id = source.id;
        if let Some(session) = &self.session {
            session.queue.append(source);
        }
        Ok(id)
    }

    fn take_next(&mut self) -> bool {
        self.session.as_ref().is_some_and(|session| session.queue.clear() > 0)
    }

    fn set_paused(&mut self, paused: bool) {
        if let Some(session) = &self.session {
            session.controls.paused.store(paused, Ordering::Relaxed);
        }
    }

    fn set_volume(&mut self, volume: Volume) {
        self.volume.set(volume);
    }

    fn stop(&mut self) {
        self.session = None;
    }

    /// The old device is closed first, as it may hold what the new one needs. If this fails, it's
    /// tried again when audio next starts.
    fn reopen(&mut self) -> Result<(), OutputError> {
        self.release();
        let sink = Self::open_device(&self.events)?;
        self.mixer = sink.mixer().clone();
        self._device = Some(sink);
        self.closed = false;
        Ok(())
    }

    fn release(&mut self) {
        self.stop();
        self._device = None;
        self.closed = true;
    }

    fn position(&self) -> Duration {
        self.session.as_ref().map_or(Duration::ZERO, |session| {
            let frames = session.controls.frames.load(Ordering::Relaxed);
            Duration::from_secs_f64(frames as f64 / f64::from(RATE.get()))
        })
    }
}

/// An error, followed by each of its causes. rodio's errors only say what failed, and keep why as
/// their source.
fn describe(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// A decoder as a single span, because its format doesn't change. Otherwise, the resampler starts
/// again for each packet, which stretches the audio.
struct Continuous(Decoder<Cursor<Arc<[u8]>>>);

impl Iterator for Continuous {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        self.0.next()
    }
}

impl Source for Continuous {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.0.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.0.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.0.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.0.try_seek(position)
    }
}

/// Audio that reports when it starts and ends, and its position.
struct Tracked {
    source: UniformSourceIterator<Continuous>,
    id: SourceId,
    controls: Arc<Controls>,
    events: AudioEvents,
    first_frame: u64,
    samples: u64,
    state: TrackedState,
}

#[derive(PartialEq, Eq)]
enum TrackedState {
    Waiting,
    Playing,
    Ended,
}

impl Iterator for Tracked {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.state == TrackedState::Waiting {
            self.state = TrackedState::Playing;
            self.controls.frames.store(self.first_frame, Ordering::Relaxed);
            (self.events)(AudioEvent::Started(self.id));
        }
        let sample = self.source.next();
        if sample.is_some() {
            self.samples += 1;
            let frames = self.samples / u64::from(CHANNELS.get());
            self.controls.frames.store(self.first_frame + frames, Ordering::Relaxed);
        } else if mem::replace(&mut self.state, TrackedState::Ended) == TrackedState::Playing {
            (self.events)(AudioEvent::Ended(self.id));
        }
        sample
    }
}

impl Source for Tracked {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        CHANNELS
    }

    fn sample_rate(&self) -> SampleRate {
        RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported { underlying_source: "Tracked" })
    }
}

/// A queue that can be paused and stopped, and has a volume. These only change between frames, so
/// that the channels stay in order and match.
struct SessionSource {
    queue: SourcesQueueOutput,
    controls: Arc<Controls>,
    volume: Arc<SharedVolume>,
    mid_frame: bool,
    silent: bool,
    multiplier: f32,
}

impl Iterator for SessionSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if !self.mid_frame {
            if self.controls.stopped.load(Ordering::Relaxed) {
                return None;
            }
            self.silent = self.controls.paused.load(Ordering::Relaxed);
            self.multiplier = self.volume.multiplier();
        }
        self.mid_frame = !self.mid_frame;
        if self.silent {
            Some(0.0)
        } else {
            self.queue.next().map(|sample| sample * self.multiplier)
        }
    }
}

impl Source for SessionSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        CHANNELS
    }

    fn sample_rate(&self) -> SampleRate {
        RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported { underlying_source: "SessionSource" })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use rodio::mixer::{self, MixerSource};

    use super::*;

    /// 16-bit stereo, with each frame's left sample counting up from `first`, and its right
    /// sample the negative of that.
    fn wav(rate: u32, first: i16, frames: i16) -> Audio {
        let data_len = frames as u32 * 4;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data_len).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend(1_u16.to_le_bytes());
        bytes.extend(2_u16.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 4).to_le_bytes());
        bytes.extend(4_u16.to_le_bytes());
        bytes.extend(16_u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(data_len.to_le_bytes());
        for value in first..first + frames {
            bytes.extend(value.to_le_bytes());
            bytes.extend((-value).to_le_bytes());
        }
        Audio { bytes: bytes.into(), extension: "wav".into() }
    }

    struct Fixture {
        output: RodioOutput,
        device: MixerSource,
        events: Arc<Mutex<Vec<AudioEvent>>>,
    }

    impl Fixture {
        fn new() -> Self {
            let events = Arc::new(Mutex::new(Vec::new()));
            let sent = Arc::clone(&events);
            let (mixer, device) = mixer::mixer(CHANNELS, RATE);
            let on_event: AudioEvents = Arc::new(move |event| sent.lock().unwrap().push(event));
            Fixture { output: RodioOutput::with_mixer(mixer, on_event), device, events }
        }

        /// The left samples of the next frames, after checking them against the right.
        fn play(&mut self, frames: usize) -> Vec<i16> {
            let sample = |sample: f32| (sample * 32768.0).round() as i16;
            (0..frames)
                .map_while(|_| {
                    let left = sample(self.device.next()?);
                    assert_eq!(sample(self.device.next()?), -left);
                    Some(left)
                })
                .collect()
        }

        fn events(&self) -> Vec<AudioEvent> {
            mem::take(&mut self.events.lock().unwrap())
        }
    }

    fn started(id: SourceId) -> AudioEvent {
        AudioEvent::Started(id)
    }

    fn ended(id: SourceId) -> AudioEvent {
        AudioEvent::Ended(id)
    }

    /// Opens the system's real default device, without playing anything, so it's only run when asked
    /// for, with `cargo test -- --ignored`.
    #[test]
    #[ignore = "needs an audio device"]
    fn opens_the_default_device() {
        let events: AudioEvents = Arc::new(|event| panic!("{event:?}"));
        if let Err(error) = RodioOutput::open(events) {
            panic!("{error}");
        }
    }

    #[test]
    fn plays_without_a_gap() {
        let mut fixture = Fixture::new();
        let a = fixture.output.start(&wav(44100, 1, 1000), Duration::ZERO, false).unwrap();
        let b = fixture.output.set_next(&wav(44100, 1001, 1000)).unwrap();
        assert_eq!(fixture.play(1000), (1..=1000).collect::<Vec<_>>());
        assert_eq!(fixture.events(), [started(a)]);
        assert_eq!(fixture.play(1000), (1001..=2000).collect::<Vec<_>>());
        assert_eq!(fixture.events(), [ended(a), started(b)]);
        assert_eq!(fixture.play(2), [0, 0]);
        assert_eq!(fixture.events(), [ended(b)]);
    }

    #[test]
    fn next_can_be_replaced_until_it_starts() {
        let mut fixture = Fixture::new();
        fixture.output.start(&wav(44100, 1, 1000), Duration::ZERO, false).unwrap();
        fixture.output.set_next(&wav(44100, 5001, 1000)).unwrap();
        fixture.play(500);
        assert!(fixture.output.take_next());
        assert!(!fixture.output.take_next());
        fixture.output.set_next(&wav(44100, 1001, 1000)).unwrap();
        assert_eq!(fixture.play(600), (501..=1100).collect::<Vec<_>>());
        assert!(!fixture.output.take_next());
    }

    #[test]
    fn next_can_be_set_after_the_end() {
        let mut fixture = Fixture::new();
        fixture.output.start(&wav(44100, 1, 100), Duration::ZERO, false).unwrap();
        fixture.play(200);
        fixture.output.set_next(&wav(44100, 1, 100)).unwrap();
        let played = fixture.play(2000);
        let sounding: Vec<_> = played.into_iter().filter(|&sample| sample != 0).collect();
        assert_eq!(sounding, (1..=100).collect::<Vec<_>>());
    }

    #[test]
    fn starts_at_a_position_and_reports_it() {
        let mut fixture = Fixture::new();
        let position = Duration::from_millis(100);
        fixture.output.start(&wav(44100, 1, 10000), position, false).unwrap();
        assert_eq!(fixture.output.position(), position);
        assert_eq!(fixture.play(441)[0], 4411);
        assert_eq!(fixture.output.position(), Duration::from_millis(110));
        fixture.output.set_next(&wav(44100, 1, 1000)).unwrap();
        fixture.play(10000 - 4410 - 441 + 441);
        assert_eq!(fixture.output.position(), Duration::from_millis(10));
    }

    #[test]
    fn pausing_is_silent_and_resumes_exactly() {
        let mut fixture = Fixture::new();
        fixture.output.start(&wav(44100, 1, 1000), Duration::ZERO, true).unwrap();
        assert_eq!(fixture.play(100), [0; 100]);
        assert!(fixture.events().is_empty());
        fixture.output.set_paused(false);
        assert_eq!(fixture.play(100), (1..=100).collect::<Vec<_>>());
        fixture.output.set_paused(true);
        assert_eq!(fixture.play(100), [0; 100]);
        fixture.output.set_paused(false);
        assert_eq!(fixture.play(100), (101..=200).collect::<Vec<_>>());
    }

    #[test]
    fn volume_applies_now_and_later() {
        let mut fixture = Fixture::new();
        fixture.output.start(&wav(44100, 1001, 1000), Duration::ZERO, false).unwrap();
        fixture.play(1);
        fixture.output.set_volume(Volume::new(0.5));
        // Half of the way is an eighth of the samples.
        assert_eq!(fixture.play(3), [125, 125, 126]);
        fixture.output.start(&wav(44100, 2000, 1000), Duration::ZERO, false).unwrap();
        assert_eq!(fixture.play(1), [250]);
        fixture.output.set_volume(Volume::new(0.0));
        assert_eq!(fixture.play(1), [0]);
        fixture.output.set_volume(Volume::FULL);
        assert_eq!(fixture.play(1), [2002]);
    }

    #[test]
    fn volume_is_limited() {
        for (position, limited) in [(-1.0, 0.0), (0.3, 0.3), (2.0, 1.0), (f64::NAN, 0.0)] {
            assert_eq!(Volume::new(position).position(), limited);
        }
        assert_eq!(Volume::FULL.multiplier(), 1.0);
        assert_eq!(Volume::new(0.0).multiplier(), 0.0);
        assert_eq!(Volume::from_percent(100), Some(Volume::FULL));
        assert_eq!(Volume::from_percent(101), None);
    }

    #[test]
    fn starting_replaces_what_is_playing() {
        let mut fixture = Fixture::new();
        fixture.output.start(&wav(44100, 1, 1000), Duration::ZERO, false).unwrap();
        fixture.output.set_next(&wav(44100, 5001, 1000)).unwrap();
        fixture.play(100);
        fixture.output.start(&wav(44100, 2001, 1000), Duration::ZERO, false).unwrap();
        assert_eq!(fixture.play(1000), (2001..=3000).collect::<Vec<_>>());
    }

    #[test]
    fn resamples_other_rates() {
        let mut fixture = Fixture::new();
        let a = fixture.output.start(&wav(48000, 1, 4800), Duration::ZERO, false).unwrap();
        let b = fixture.output.set_next(&wav(44100, 1, 1000)).unwrap();
        fixture.play(5000);
        assert_eq!(fixture.events(), [started(a), ended(a), started(b)]);
        // 4800 frames at 48 kHz are 4410, give or take one for rounding.
        let frames = fixture.output.position().as_secs_f64() * 44100.0;
        assert!((frames - 590.0).abs() < 2.0, "{frames}");
    }

    #[test]
    fn undecodable_audio_is_an_error() {
        let mut fixture = Fixture::new();
        let audio = Audio { bytes: b"not audio".as_slice().into(), extension: "flac".into() };
        fixture.output.start(&wav(44100, 1, 1000), Duration::ZERO, false).unwrap();
        fixture.play(100);
        let result = fixture.output.start(&audio, Duration::ZERO, false);
        assert!(matches!(result, Err(OutputError::Decode(_))));
        assert_eq!(fixture.play(100), (101..=200).collect::<Vec<_>>());
    }
}
