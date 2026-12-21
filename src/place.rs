//! Where a call is: at this computer, or on a phone (`Far`), whose microphone and speaker are at
//! the other end of a connection. The threads that listen and speak go by `Site`.

use crate::audio::{self, MIC_RATE, Speaker};
use crate::tts::Audio;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Samples a second to a phone, which is what the voices make. From it come `MIC_RATE`.
pub const RATE: u32 = 24_000;
/// How long a phone in a call may be gone before the call ends.
pub const GRACE: Duration = Duration::from_secs(20);
/// Sent to a phone in pieces this long, so little is on its way when somebody is cut off.
const PIECE: usize = RATE as usize / 5;
/// How much later than it should a phone may say that it played something, before it is taken to
/// have: the microphone stays shut for as long.
const LATE: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
pub enum Place {
    /// This computer's microphone and speaker.
    #[default]
    Here,
    Far(Far),
}

/// Where the call is now, and a number that is another each time it starts, ends or moves.
#[derive(Clone, Default)]
pub struct Site(Arc<Mutex<(u64, Place)>>);

impl Site {
    pub fn now(&self) -> (u64, Place) {
        locked(&self.0).clone()
    }

    pub fn number(&self) -> u64 {
        locked(&self.0).0
    }

    pub fn go(&self, place: Place) {
        let mut now = locked(&self.0);
        *now = (now.0 + 1, place);
    }

    /// The phone the call is on, if it is on one.
    pub fn far(&self) -> Option<Far> {
        match &locked(&self.0).1 {
            Place::Here => None,
            Place::Far(far) => Some(far.clone()),
        }
    }
}

/// What a phone in a call is sent.
pub enum Out {
    /// Sound to play after what it has, as 16-bit samples. Once `now` is another run than `run` it
    /// need not be sent any more.
    Sound { run: u32, now: Arc<AtomicU32>, pcm: Vec<u8> },
    /// Forget what is not played yet: the sound to come is of this run.
    Hush(u32),
}

/// The way to the phone.
pub type Way = Box<dyn Fn(Out) + Send>;

/// The microphone and the speaker of a phone. The connection may be another one from time to time.
#[derive(Clone)]
pub struct Far(Arc<Inner>);

struct Inner {
    phone: u64,
    name: String,
    /// Another one each time what is not played yet is thrown away.
    run: Arc<AtomicU32>,
    line: Mutex<Line>,
}

struct Line {
    way: Option<Way>,
    /// Since when there is none.
    lost: Option<Instant>,
    /// Samples of this run sent, and played as far as the phone said.
    sent: u64,
    played: u64,
    /// When what was sent is over, had it been played at once.
    until: Instant,
    /// How loud it is from when, for the activity bars.
    loud: VecDeque<(Instant, f32)>,
    /// The thread that listens, while the call's microphone is this one.
    ears: Option<Sender<Vec<f32>>>,
}

fn locked<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Far {
    pub fn new(phone: u64, name: &str, way: Way) -> Far {
        let line = Line {
            way: Some(way),
            lost: None,
            sent: 0,
            played: 0,
            until: Instant::now(),
            loud: VecDeque::new(),
            ears: None,
        };
        Far(Arc::new(Inner { phone, name: name.into(), run: Arc::default(), line: Mutex::new(line) }))
    }

    pub fn phone(&self) -> u64 {
        self.0.phone
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// The phone is back, over another connection.
    pub fn back(&self, way: Way) {
        let mut line = locked(&self.0.line);
        self.forget(&mut line);
        (line.way, line.lost) = (Some(way), None);
    }

    /// Its connection was lost. What it had not played is taken for played: nobody waits for it.
    pub fn lose(&self) {
        let mut line = locked(&self.0.line);
        self.forget(&mut line);
        (line.way, line.lost) = (None, Some(Instant::now()));
    }

    /// Whether it has been gone for longer than it may.
    pub fn gone(&self) -> bool {
        locked(&self.0.line).lost.is_some_and(|since| since.elapsed() > GRACE)
    }

    fn forget(&self, line: &mut Line) {
        self.0.run.fetch_add(1, Ordering::Relaxed);
        (line.sent, line.played, line.until) = (0, 0, Instant::now());
        line.loud.clear();
    }

    /// Its microphone's sound, as 16-bit samples at `MIC_RATE`.
    pub fn heard(&self, pcm: &[u8]) {
        let samples: Vec<f32> =
            pcm.as_chunks::<2>().0.iter().map(|two| i16::from_le_bytes(*two) as f32 / i16::MAX as f32).collect();
        // More than a second in one piece is no microphone.
        if let Some(ears) = &locked(&self.0.line).ears
            && !samples.is_empty()
            && samples.len() <= MIC_RATE as usize
        {
            let _ = ears.send(samples);
        }
    }

    /// The phone has played this many samples of a run.
    pub fn played(&self, run: u32, samples: u32) {
        let mut line = locked(&self.0.line);
        if run == self.0.run.load(Ordering::Relaxed) {
            line.played = line.played.max(samples.into());
        }
    }

    /// Send what its microphone hears here, until what is returned is dropped.
    pub fn listen(&self, ears: Sender<Vec<f32>>) -> Listening {
        locked(&self.0.line).ears = Some(ears);
        Listening(self.clone())
    }

    /// How loud what it plays about now is.
    pub fn loudness(&self) -> f32 {
        let (mut line, now) = (locked(&self.0.line), Instant::now());
        while line.loud.get(1).is_some_and(|(from, _)| *from <= now) {
            line.loud.pop_front();
        }
        if now >= line.until {
            return 0.0;
        }
        line.loud.front().map_or(0.0, |(_, loud)| *loud)
    }

    #[cfg(test)]
    pub fn lost_since(&self, since: Instant) {
        locked(&self.0.line).lost = Some(since);
    }
}

impl Speaker for Far {
    fn play(&self, audio: &Audio) {
        let samples: Vec<f32> = audio::resampled(audio, RATE).collect();
        let mut line = locked(&self.0.line);
        let Some(way) = line.way.take() else { return };
        let run = self.0.run.load(Ordering::Relaxed);
        for piece in samples.chunks(PIECE) {
            let pcm =
                piece.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes()).collect();
            way(Out::Sound { run, now: self.0.run.clone(), pcm });
            let from = line.until.max(Instant::now());
            let loud = (piece.iter().map(|s| s * s).sum::<f32>() / piece.len() as f32).sqrt();
            line.loud.push_back((from, loud));
            line.until = from + Duration::from_secs_f64(piece.len() as f64 / RATE as f64);
            line.sent += piece.len() as u64;
        }
        line.way = Some(way);
    }

    fn stop(&self) {
        if self.idle() {
            return;
        }
        let mut line = locked(&self.0.line);
        self.forget(&mut line);
        if let Some(way) = &line.way {
            way(Out::Hush(self.0.run.load(Ordering::Relaxed)));
        }
    }

    /// It has said that it played everything, not only been sent it: the microphone opens on this.
    fn idle(&self) -> bool {
        let line = locked(&self.0.line);
        line.played >= line.sent || Instant::now() > line.until + LATE
    }
}

/// A phone's microphone, listened to.
pub struct Listening(Far);

impl Drop for Listening {
    fn drop(&mut self) {
        locked(&self.0.0.line).ears = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn far() -> (Far, mpsc::Receiver<Out>) {
        let (send, sent) = mpsc::channel();
        (Far::new(1, "Pixel", Box::new(move |out| drop(send.send(out)))), sent)
    }

    fn second() -> Audio {
        Audio { samples: vec![0.5; RATE as usize], rate: RATE }
    }

    #[test]
    fn a_phone_is_idle_once_it_said_it_played_everything() {
        let (far, sent) = far();
        assert!(far.idle());
        far.play(&second());
        assert!(!far.idle(), "sent is not played");
        let bytes: usize =
            sent.try_iter().map(|out| if let Out::Sound { pcm, .. } = out { pcm.len() } else { 0 }).sum();
        assert_eq!(bytes, 2 * RATE as usize);
        assert!((far.loudness() - 0.5).abs() < 0.01);
        far.played(0, RATE - 1);
        assert!(!far.idle());
        far.played(0, RATE);
        assert!(far.idle());
        far.stop();
        assert_eq!(sent.try_iter().count(), 0, "there is nothing to stop");
    }

    #[test]
    fn what_is_stopped_is_not_waited_for() {
        let (far, sent) = far();
        far.play(&second());
        far.stop();
        assert!(far.idle());
        assert_eq!(far.loudness(), 0.0);
        let sent: Vec<Out> = sent.try_iter().collect();
        assert!(matches!(sent.last(), Some(Out::Hush(1))));
        assert!(matches!(&sent[0], Out::Sound { run: 0, now, .. } if now.load(Ordering::Relaxed) == 1), "not sent on");
        // What it still says of the run before counts for nothing.
        far.play(&second());
        far.played(0, RATE);
        assert!(!far.idle());
        far.played(1, RATE);
        assert!(far.idle());
    }

    #[test]
    fn a_phone_that_is_lost_is_not_waited_for_and_goes_on_when_back() {
        let (far, _sent) = far();
        far.play(&second());
        far.lose();
        assert!(far.idle());
        far.play(&second());
        assert!(far.idle(), "nobody hears it");
        assert!(!far.gone());
        far.lost_since(Instant::now() - GRACE - Duration::from_secs(1));
        assert!(far.gone());
        let (send, sent) = mpsc::channel();
        far.back(Box::new(move |out| drop(send.send(out))));
        assert!(!far.gone());
        far.play(&second());
        assert!(!far.idle() && sent.try_iter().count() > 0);
    }

    #[test]
    fn its_microphone_is_heard_only_while_listened_to() {
        let (far, _sent) = far();
        let (ears, heard) = mpsc::channel();
        far.heard(&[0, 64]);
        let listening = far.listen(ears);
        far.heard(&[0, 64, 0, 192]);
        far.heard(&vec![0; 3 * MIC_RATE as usize]);
        let block = heard.try_recv().unwrap();
        assert!((block[0] - 0.5).abs() < 0.001 && (block[1] + 0.5).abs() < 0.001);
        assert!(heard.try_recv().is_err(), "too much at once");
        drop(listening);
        far.heard(&[0, 64]);
        assert!(heard.try_recv().is_err());
    }
}
