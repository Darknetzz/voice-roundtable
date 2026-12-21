//! Speaker playback and microphone capture. The devices are in `audio/device.rs`, left out of a
//! build without `voice`.

#[cfg(feature = "voice")]
mod device;
#[cfg(not(feature = "voice"))]
#[path = "audio/no_device.rs"]
mod device;

pub use device::{Player, Recording, has_mic, open_mic};

use crate::tts::Audio;
use anyhow::Result;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::{Duration, Instant};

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

/// How far the activity bars reach (0 to 1) for a loudness, full at `full`. The square root
/// keeps quiet speech visible.
pub fn reach(loudness: f32, full: f32) -> f32 {
    (loudness / full).clamp(0.0, 1.0).sqrt()
}

/// A speaker that can go away, as a headset does.
trait Device: Speaker {
    fn lost(&self) -> bool;
    /// Take what is not played yet.
    fn rest(&self) -> Audio;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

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
}
