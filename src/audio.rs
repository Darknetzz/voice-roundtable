//! Sound device plumbing: speaker playback and microphone capture, both through cpal.

use crate::tts::Audio;
use anyhow::{Context, Result, bail};
use cpal::SampleFormat;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// Plays queued audio on the default output device.
pub struct Player {
    queue: Arc<Mutex<VecDeque<f32>>>,
    rate: u32,
    _stream: cpal::Stream,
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
        let failed = |e: cpal::Error| eprintln!("speaker: {e}");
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
            level.store((power / frames.max(1) as f32).sqrt().to_bits(), Ordering::Relaxed);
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
        Ok(Player { queue, rate, _stream: stream })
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

/// Opens the default microphone and sends mono 16 kHz samples until the stream is dropped.
pub fn open_mic(samples: Sender<Vec<f32>>) -> Result<cpal::Stream> {
    let device = cpal::default_host().default_input_device().context("no microphone found")?;
    let supported = device.default_input_config()?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let channels = config.channels as usize;
    let mut down = Downsampler::new(config.sample_rate);
    let failed = |e: cpal::Error| eprintln!("microphone: {e}");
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
