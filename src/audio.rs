//! Sound device plumbing: speaker playback and microphone capture, both through cpal.

use crate::tts::Audio;
use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Plays queued audio on what is the default output device as it is opened. Once that is gone it is
/// `lost`, and plays no more: `Output` opens another.
pub struct Player {
    queue: Arc<Mutex<VecDeque<f32>>>,
    rate: u32,
    level: Arc<AtomicU32>,
    lost: Arc<AtomicBool>,
    stream: Option<cpal::Stream>,
}

/// Something that plays sound: this computer's speaker, or a phone's.
pub trait Speaker {
    /// Queue audio after whatever is already playing.
    fn play(&self, audio: &Audio);
    /// Drop what is not played yet.
    fn stop(&self);
    /// Everything has been played.
    fn idle(&self) -> bool;
}

/// The audio at another rate. Linear interpolation: plenty for speech.
pub fn resampled(audio: &Audio, rate: u32) -> impl Iterator<Item = f32> {
    let step = audio.rate as f64 / rate as f64;
    let wanted = (audio.samples.len() as f64 / step) as usize;
    (0..wanted).map(move |i| {
        let at = i as f64 * step;
        let (left, mix) = (at as usize, at.fract() as f32);
        let a = audio.samples[left];
        let b = audio.samples.get(left + 1).copied().unwrap_or(a);
        a + (b - a) * mix
    })
}

/// Playback gain for a volume in percent. Squared, so the slider feels even to the ear.
pub fn gain(percent: u32) -> f32 {
    (percent.min(100) as f32 / 100.0).powi(2)
}

/// How far the activity bars reach (0 to 1) for a loudness, full at `full`. The square root
/// keeps quiet speech visible.
pub fn reach(loudness: f32, full: f32) -> f32 {
    (loudness / full).clamp(0.0, 1.0).sqrt()
}

/// The queue, also after a thread that held it panicked: the sound goes on.
fn locked(queue: &Mutex<VecDeque<f32>>) -> std::sync::MutexGuard<'_, VecDeque<f32>> {
    queue.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a stream that said this has to be opened again: its device is gone, or is no longer the
/// default one. The others are hitches that it goes on after.
fn ends(error: ErrorKind) -> bool {
    !matches!(error, ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged)
}

/// What a stream does with an error: says it, and marks itself lost if it cannot go on.
fn watched(what: &'static str, lost: Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |e| {
        eprintln!("{what}: {e}");
        if ends(e.kind()) {
            lost.store(true, Ordering::Relaxed);
        }
    }
}

impl Player {
    /// `volume` is in percent and is read as audio plays, so a change is heard at once.
    /// `level` is given the loudness of what plays, before the volume (the bits of an `f32`).
    pub fn open(volume: Arc<AtomicU32>, level: Arc<AtomicU32>) -> Result<Player> {
        let device = cpal::default_host().default_output_device().context("no speaker or headphones found")?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let channels = config.channels as usize;
        let rate = config.sample_rate;
        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let source = queue.clone();
        let lost = Arc::new(AtomicBool::new(false));
        let failed = watched("speaker", lost.clone());
        let loudness = level.clone();
        // What the device asks for comes off the queue, silence when it is empty.
        let fill = move |out: &mut dyn Iterator<Item = &mut [f32]>| {
            let gain = gain(volume.load(Ordering::Relaxed));
            let mut queue = locked(&source);
            let (mut power, mut frames) = (0.0, 0);
            for frame in out {
                let sample = queue.pop_front().unwrap_or(0.0);
                power += sample * sample;
                frames += 1;
                frame.fill(sample * gain);
            }
            loudness.store((power / frames.max(1) as f32).sqrt().to_bits(), Ordering::Relaxed);
        };
        let stream = match format {
            SampleFormat::F32 => device.build_output_stream(
                config,
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| fill(&mut out.chunks_mut(channels)),
                failed,
                None,
            )?,
            SampleFormat::I16 => {
                let mut mixed = Vec::new();
                device.build_output_stream(
                    config,
                    move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                        mixed.resize(out.len(), 0.0);
                        fill(&mut mixed.chunks_mut(channels));
                        for (to, from) in out.iter_mut().zip(&mixed) {
                            *to = (from.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        }
                    },
                    failed,
                    None,
                )?
            }
            other => bail!("unsupported speaker sample format {other}"),
        };
        stream.play()?;
        Ok(Player { queue, rate, level, lost, stream: Some(stream) })
    }
}

impl Speaker for Player {
    fn play(&self, audio: &Audio) {
        locked(&self.queue).extend(resampled(audio, self.rate));
    }

    fn stop(&self) {
        locked(&self.queue).clear();
    }

    fn idle(&self) -> bool {
        locked(&self.queue).is_empty()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // The stream first, so that it does not set the level again.
        self.stream = None;
        self.level.store(0, Ordering::Relaxed);
    }
}

/// A speaker that can go away, as a headset does.
trait Device: Speaker {
    fn lost(&self) -> bool;
    /// Take what is not played yet.
    fn rest(&self) -> Audio;
}

impl Device for Player {
    fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    fn rest(&self) -> Audio {
        Audio { samples: locked(&self.queue).drain(..).collect(), rate: self.rate }
    }
}

/// How long the rest of what was playing waits for another device: Windows takes a moment to pick one.
const PATIENCE: Duration = Duration::from_secs(2);
/// How long between tries meanwhile.
const AGAIN: Duration = Duration::from_millis(100);

/// This computer's speaker, whichever device that is now: opened when there is something to play, and
/// again when the device was lost.
pub struct Output {
    open: Box<dyn Fn() -> Result<Box<dyn Device>>>,
    state: RefCell<Playing>,
}

#[derive(Default)]
struct Playing {
    device: Option<Box<dyn Device>>,
    /// Since when another device is looked for, and when that was last tried.
    lost: Option<Instant>,
    tried: Option<Instant>,
    /// What is to be played on it.
    left: Vec<Audio>,
}

impl Output {
    /// `volume` and `level` are as for `Player::open`. No device is opened yet.
    pub fn new(volume: Arc<AtomicU32>, level: Arc<AtomicU32>) -> Output {
        Output::with(move || Ok(Box::new(Player::open(volume.clone(), level.clone())?)))
    }

    fn with(open: impl Fn() -> Result<Box<dyn Device>> + 'static) -> Output {
        Output { open: Box::new(open), state: RefCell::default() }
    }

    /// Have a device open for what comes next, or say why there is none.
    pub fn ready(&self) -> Result<()> {
        let mut state = self.state.borrow_mut();
        if state.device.as_ref().is_some_and(|device| !device.lost()) {
            return Ok(());
        }
        *state = Playing::default();
        state.device = Some((self.open)()?);
        Ok(())
    }

    /// Go on with another device if the one playing was lost, for as long as `PATIENCE`. Then what is
    /// left is dropped, so that nobody waits for it.
    fn mend(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(gone) = state.device.take_if(|device| device.lost()) {
            state.left.push(gone.rest());
            (state.lost, state.tried) = (Some(Instant::now()), None);
        }
        let Some(since) = state.lost else { return };
        if since.elapsed() > PATIENCE {
            *state = Playing::default();
        } else if state.tried.is_none_or(|last| last.elapsed() > AGAIN) {
            state.tried = Some(Instant::now());
            if let Ok(device) = (self.open)() {
                state.left.iter().for_each(|audio| device.play(audio));
                *state = Playing { device: Some(device), ..Playing::default() };
            }
        }
    }
}

impl Speaker for Output {
    fn play(&self, audio: &Audio) {
        self.mend();
        let mut state = self.state.borrow_mut();
        match &state.device {
            Some(device) => device.play(audio),
            None if state.lost.is_some() => {
                state.left.push(Audio { samples: audio.samples.clone(), rate: audio.rate });
            }
            None => {}
        }
    }

    fn stop(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(device) = &state.device {
            device.stop();
        }
        state.left.clear();
    }

    fn idle(&self) -> bool {
        self.mend();
        let state = self.state.borrow();
        match &state.device {
            Some(device) => device.idle(),
            None => state.left.iter().all(|audio| audio.samples.is_empty()),
        }
    }
}

/// The chime when a call starts (`rising`) or ends (falling): two short notes, 250 ms in all.
pub fn chime(rising: bool) -> Audio {
    const RATE: u32 = 24_000;
    const NOTE: usize = RATE as usize / 8; // 125 ms
    const FADE: usize = RATE as usize / 100; // 10 ms at each end, so it does not click
    let mut notes = [659.25, 987.77]; // E5, B5
    if !rising {
        notes.reverse();
    }
    let samples = notes
        .into_iter()
        .flat_map(|pitch: f32| {
            (0..NOTE).map(move |i| {
                let t = i as f32 / RATE as f32;
                let edges = (i.min(NOTE - 1 - i) as f32 / FADE as f32).min(1.0);
                0.3 * edges * (-t * 12.0).exp() * (std::f32::consts::TAU * pitch * t).sin()
            })
        })
        .collect();
    Audio { samples, rate: RATE }
}

/// The sound of a message that comes without being spoken: one soft, high note, 150 ms.
pub fn ping() -> Audio {
    const RATE: u32 = 24_000;
    const LONG: usize = RATE as usize * 3 / 20;
    const FADE: usize = RATE as usize / 100;
    let samples = (0..LONG)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let edges = (i.min(LONG - 1 - i) as f32 / FADE as f32).min(1.0);
            0.2 * edges * (-t * 20.0).exp() * (std::f32::consts::TAU * 1318.5 * t).sin() // E6
        })
        .collect();
    Audio { samples, rate: RATE }
}

pub const MIC_RATE: u32 = 16_000;

/// Whether there is a default microphone that says how it records. It is not opened.
pub fn has_mic() -> bool {
    cpal::default_host().default_input_device().is_some_and(|device| device.default_input_config().is_ok())
}

/// Opens the default microphone and sends mono 16 kHz samples until the stream is dropped. `lost` is
/// set once it has to be opened again: it is gone, or another one is the default.
pub fn open_mic(samples: Sender<Vec<f32>>, lost: Arc<AtomicBool>) -> Result<cpal::Stream> {
    let device = cpal::default_host().default_input_device().context("no microphone found")?;
    let supported = device.default_input_config()?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let channels = config.channels as usize;
    let mut down = Downsampler::new(config.sample_rate);
    let failed = watched("microphone", lost);
    let mut deliver = move |frames: &mut dyn Iterator<Item = f32>| {
        let block: Vec<f32> = frames.filter_map(|s| down.push(s)).collect();
        if !block.is_empty() {
            let _ = samples.send(block);
        }
    };
    let stream = match format {
        SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                deliver(&mut data.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
            },
            failed,
            None,
        )?,
        SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                deliver(
                    &mut data
                        .chunks(channels)
                        .map(|f| f.iter().map(|s| *s as f32 / i16::MAX as f32).sum::<f32>() / channels as f32),
                );
            },
            failed,
            None,
        )?,
        other => bail!("unsupported microphone sample format {other}"),
    };
    stream.play()?;
    Ok(stream)
}

/// Averages input samples down to 16 kHz. The averaging doubles as a crude low-pass filter.
struct Downsampler {
    step: f64,
    position: f64,
    sum: f32,
    count: u32,
}

impl Downsampler {
    fn new(from_rate: u32) -> Self {
        Downsampler { step: from_rate as f64 / MIC_RATE as f64, position: 0.0, sum: 0.0, count: 0 }
    }

    fn push(&mut self, sample: f32) -> Option<f32> {
        self.sum += sample;
        self.count += 1;
        self.position += 1.0;
        if self.position < self.step {
            return None;
        }
        self.position -= self.step;
        let out = self.sum / self.count as f32;
        (self.sum, self.count) = (0.0, 0);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bars_reach_further_for_louder_sound_and_no_further_than_the_edges() {
        assert_eq!(reach(0.0, 0.2), 0.0);
        assert_eq!(reach(0.05, 0.2), 0.5);
        assert_eq!(reach(0.2, 0.2), 1.0);
        assert_eq!(reach(3.0, 0.2), 1.0);
    }

    #[test]
    fn the_end_chime_is_the_start_chime_with_its_notes_swapped() {
        let (start, end) = (chime(true), chime(false));
        let seconds = start.samples.len() as f32 / start.rate as f32;
        assert!((0.2..=0.3).contains(&seconds), "{seconds} s");
        let half = start.samples.len() / 2;
        assert_eq!(start.samples[..half], end.samples[half..]);
        assert_eq!(start.samples[half..], end.samples[..half]);
        assert!(start.samples.iter().all(|s| s.abs() <= 0.3));
        assert_eq!((start.samples[0], *start.samples.last().unwrap()), (0.0, 0.0));
    }

    #[derive(Default)]
    struct Wire {
        plugged: AtomicBool,
        opened: AtomicU32,
        queue: Mutex<Vec<f32>>,
    }

    /// A headset that plays nothing by itself: what it was given stays in `queue`.
    struct Headset(Arc<Wire>);

    impl Speaker for Headset {
        fn play(&self, audio: &Audio) {
            self.0.queue.lock().unwrap().extend(&audio.samples);
        }
        fn stop(&self) {
            self.0.queue.lock().unwrap().clear();
        }
        fn idle(&self) -> bool {
            self.0.queue.lock().unwrap().is_empty()
        }
    }

    impl Device for Headset {
        fn lost(&self) -> bool {
            !self.0.plugged.load(Ordering::Relaxed)
        }
        fn rest(&self) -> Audio {
            Audio { samples: self.0.queue.lock().unwrap().drain(..).collect(), rate: 24_000 }
        }
    }

    fn headset() -> (Output, Arc<Wire>) {
        let wire = Arc::new(Wire::default());
        let there = wire.clone();
        let output = Output::with(move || {
            there.opened.fetch_add(1, Ordering::Relaxed);
            anyhow::ensure!(there.plugged.load(Ordering::Relaxed), "none found");
            Ok(Box::new(Headset(there.clone())))
        });
        (output, wire)
    }

    fn sound(of: f32) -> Audio {
        Audio { samples: vec![of; 2], rate: 24_000 }
    }

    #[test]
    fn a_speaker_that_was_not_there_is_looked_for_again() {
        let (output, wire) = headset();
        assert!(output.ready().is_err());
        output.play(&sound(0.1));
        assert!(output.idle(), "nobody waits for what cannot be played");
        wire.plugged.store(true, Ordering::Relaxed);
        output.ready().unwrap();
        output.play(&sound(0.2));
        assert!(!output.idle());
        output.ready().unwrap();
        assert_eq!(wire.opened.load(Ordering::Relaxed), 2, "one that works is kept");
        assert_eq!(*wire.queue.lock().unwrap(), [0.2, 0.2]);
    }

    #[test]
    fn what_was_playing_goes_on_when_the_speaker_is_back() {
        let (output, wire) = headset();
        wire.plugged.store(true, Ordering::Relaxed);
        output.ready().unwrap();
        output.play(&sound(0.1));
        wire.plugged.store(false, Ordering::Relaxed);
        assert!(!output.idle());
        output.play(&sound(0.2));
        assert!(wire.queue.lock().unwrap().is_empty());
        wire.plugged.store(true, Ordering::Relaxed);
        std::thread::sleep(AGAIN + Duration::from_millis(20));
        assert!(!output.idle());
        assert_eq!(*wire.queue.lock().unwrap(), [0.1, 0.1, 0.2, 0.2]);
    }

    #[test]
    fn a_speaker_that_stays_away_is_not_waited_for() {
        let (output, wire) = headset();
        wire.plugged.store(true, Ordering::Relaxed);
        output.ready().unwrap();
        output.play(&sound(0.1));
        wire.plugged.store(false, Ordering::Relaxed);
        assert!(!output.idle());
        output.state.borrow_mut().lost = Instant::now().checked_sub(PATIENCE + AGAIN);
        assert!(output.idle());

        // Cut off while it looks: there is nothing left to wait for either.
        wire.plugged.store(true, Ordering::Relaxed);
        output.ready().unwrap();
        output.play(&sound(0.1));
        wire.plugged.store(false, Ordering::Relaxed);
        assert!(!output.idle());
        output.stop();
        assert!(output.idle());
    }

    #[test]
    fn a_hitch_does_not_end_a_stream() {
        for kind in [ErrorKind::Xrun, ErrorKind::RealtimeDenied, ErrorKind::DeviceChanged] {
            assert!(!ends(kind), "{kind}");
        }
        for kind in [ErrorKind::DeviceNotAvailable, ErrorKind::StreamInvalidated, ErrorKind::BackendError] {
            assert!(ends(kind), "{kind}");
        }
    }

    #[test]
    fn volume_is_squared_and_capped() {
        assert_eq!(gain(0), 0.0);
        assert_eq!(gain(50), 0.25);
        assert_eq!(gain(100), 1.0);
        assert_eq!(gain(250), 1.0);
    }

    #[test]
    fn downsampler_keeps_the_rate_ratio() {
        for rate in [16_000, 44_100, 48_000] {
            let mut down = Downsampler::new(rate);
            let out = (0..rate).filter_map(|_| down.push(0.5)).count() as i64;
            assert!((out - MIC_RATE as i64).abs() <= 1, "{rate} -> {out}");
        }
    }
}
