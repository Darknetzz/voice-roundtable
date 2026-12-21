//! The sound devices themselves, through cpal.

use super::{Audio, Device, MIC_RATE, Speaker, resampled};
use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// What records until it is dropped.
pub type Recording = cpal::Stream;

/// Plays queued audio on what is the default output device as it is opened. Once that is gone it is
/// `lost`, and plays no more: `Output` opens another.
pub struct Player {
    queue: Arc<Mutex<VecDeque<f32>>>,
    rate: u32,
    level: Arc<AtomicU32>,
    lost: Arc<AtomicBool>,
    stream: Option<cpal::Stream>,
}

/// Playback gain for a volume in percent. Squared, so the slider feels even to the ear.
pub fn gain(percent: u32) -> f32 {
    (percent.min(100) as f32 / 100.0).powi(2)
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

impl Device for Player {
    fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    fn rest(&self) -> Audio {
        Audio { samples: locked(&self.queue).drain(..).collect(), rate: self.rate }
    }
}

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
