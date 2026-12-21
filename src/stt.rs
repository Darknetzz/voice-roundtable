//! Listening: microphone, end-of-speech detection, and transcription. `Transcriber` is the
//! seam for swapping Whisper out; the detector around it does not care what does the typing.

use crate::audio::{MIC_RATE, open_mic};
use crate::config::{Config, Stt};
use crate::place::{self, Place, Site};
use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

pub trait Transcriber {
    /// Mono 16 kHz audio to text. Empty when nothing was said. `languages` are the ones the
    /// speaker uses: one entry forces it, several lets the engine pick among them.
    fn transcribe(&mut self, samples: &[f32], languages: &[String]) -> Result<String>;
}

pub fn transcriber(config: &Config) -> Result<Box<dyn Transcriber>> {
    let hint = format!("{}, Claude, GPT, Grok.", config.me());
    Ok(Box::new(Whisper::load(&config.path(&config.stt.model), &config.stt, hint)?))
}

pub enum Heard {
    Ready,
    /// Speech has started.
    Speaking,
    /// Speech ended and is being transcribed.
    Working,
    Text(String),
    /// A sound that turned out not to be speech.
    Nothing,
    /// There is no microphone for the call of this number (`Site`). The next call looks again.
    NoMic {
        call: u64,
        why: String,
    },
    /// Listening ended for good.
    Failed(String),
}

/// A microphone being listened to, until this is dropped.
struct Listened {
    blocks: mpsc::Receiver<Vec<f32>>,
    lost: Arc<AtomicBool>,
    _held: (Option<cpal::Stream>, Option<place::Listening>),
}

impl Listened {
    fn open(place: &Place) -> Result<Listened> {
        let (tx, blocks) = mpsc::channel();
        let lost = Arc::new(AtomicBool::new(false));
        let held = match place {
            Place::Here => (Some(open_mic(tx, lost.clone())?), None),
            Place::Far(far) => (None, Some(far.listen(tx))),
        };
        Ok(Listened { blocks, lost, _held: held })
    }

    /// The next audio, `Disconnected` once the microphone is lost.
    fn next(&self) -> Result<Vec<f32>, mpsc::RecvTimeoutError> {
        if self.lost.load(Ordering::Relaxed) {
            return Err(mpsc::RecvTimeoutError::Disconnected);
        }
        self.blocks.recv_timeout(Duration::from_millis(100))
    }
}

/// How long a call goes on without its microphone, for a headset to come back or Windows to pick another.
const PATIENCE: Duration = Duration::from_secs(5);

/// Open the microphone again after it was lost, trying while `wanted` and there is patience.
fn reopened<T>(open: impl Fn() -> Result<T>, wanted: impl Fn() -> bool, patience: Duration) -> Result<T> {
    let since = Instant::now();
    loop {
        match open() {
            Err(_) if wanted() && since.elapsed() < patience => std::thread::sleep(Duration::from_millis(200)),
            done => return done,
        }
    }
}

/// What the thread that listens shares with the engine.
#[derive(Clone, Default)]
pub struct Ear {
    /// Whose microphone it is: this computer's, or a phone's.
    pub site: Site,
    /// The microphone itself is only opened while this is true, so nothing is captured outside a call.
    pub live: Arc<AtomicBool>,
    /// Within a call, audio is thrown away while this is false, which is how the assistants are kept
    /// from hearing themselves.
    pub open: Arc<AtomicBool>,
    /// The loudness of the latest audio (the bits of an `f32`), for a meter.
    pub level: Arc<AtomicU32>,
}

/// Runs the microphone on its own thread, by what `ear` says. New settings arrive on `changes`;
/// once nothing can send any, the thread lets go of the model and ends. It loads its own only after
/// `before`, the thread it takes over from, has ended: never two at once.
pub fn listen(
    config: &Config,
    ear: Ear,
    changes: mpsc::Receiver<Stt>,
    before: Option<JoinHandle<()>>,
    report: impl Fn(Heard) + Send + 'static,
) -> JoinHandle<()> {
    let (config, Ear { site, live, open, level }) = (config.clone(), ear);
    std::thread::spawn(move || {
        let run = move |report: &dyn Fn(Heard)| -> Result<()> {
            if let Some(before) = before {
                let _ = before.join();
            }
            let mut config = config;
            // Turned off again before it got this far.
            if !current(&changes, &mut config.stt, Duration::ZERO) {
                return Ok(());
            }
            let mut whisper = transcriber(&config)?;
            let mut stt = config.stt;
            report(Heard::Ready);
            // The call that has no microphone, until it is over.
            let mut without = None;
            loop {
                while !live.load(Ordering::Relaxed) || without == Some(site.number()) {
                    if !current(&changes, &mut stt, Duration::from_millis(50)) {
                        return Ok(());
                    }
                }
                let (call, place) = site.now();
                let mut mic = match Listened::open(&place) {
                    Ok(mic) => mic,
                    Err(e) => {
                        without = Some(call);
                        report(Heard::NoMic { call, why: format!("{e:#}") });
                        continue;
                    }
                };
                let mut detector = Detector::new(&stt);
                let on = || live.load(Ordering::Relaxed) && site.number() == call;
                while on() {
                    let was = stt.clone();
                    if !current(&changes, &mut stt, Duration::ZERO) {
                        level.store(0, Ordering::Relaxed);
                        return Ok(());
                    }
                    if stt != was {
                        detector = Detector::new(&stt);
                    }
                    let block = match mic.next() {
                        Ok(block) => block,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            // Let go of first: a phone's would otherwise shut the new one as it goes.
                            drop(mic);
                            level.store(0, Ordering::Relaxed);
                            detector.reset();
                            report(Heard::Nothing);
                            match reopened(|| Listened::open(&place), on, PATIENCE) {
                                Ok(back) => mic = back,
                                Err(e) => {
                                    without = Some(call);
                                    report(Heard::NoMic { call, why: format!("{e:#}") });
                                    break;
                                }
                            }
                            continue;
                        }
                    };
                    if !open.load(Ordering::Relaxed) {
                        level.store(0, Ordering::Relaxed);
                        detector.reset();
                        continue;
                    }
                    let loudness = (block.iter().map(|s| s * s).sum::<f32>() / block.len().max(1) as f32).sqrt();
                    level.store(loudness.to_bits(), Ordering::Relaxed);
                    for sample in block {
                        match detector.push(sample) {
                            Some(Edge::Started) => report(Heard::Speaking),
                            Some(Edge::Dropped) => report(Heard::Nothing),
                            Some(Edge::Ended(utterance)) => {
                                report(Heard::Working);
                                let text = whisper.transcribe(&utterance, &stt.languages)?;
                                report(if text.is_empty() { Heard::Nothing } else { Heard::Text(text) });
                            }
                            None => {}
                        }
                    }
                }
                // The call ended: `mic` goes here, and lets go of the microphone.
                level.store(0, Ordering::Relaxed);
                report(Heard::Nothing);
            }
        };
        if let Err(e) = run(&report) {
            report(Heard::Failed(format!("{e:#}")));
        }
    })
}

/// Take in the settings sent since, waiting this long for the first. False once nothing can send
/// any more: listening was turned off.
fn current(changes: &mpsc::Receiver<Stt>, stt: &mut Stt, wait: Duration) -> bool {
    let mut next = if wait.is_zero() {
        changes.try_recv()
    } else {
        changes.recv_timeout(wait).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => mpsc::TryRecvError::Empty,
            mpsc::RecvTimeoutError::Disconnected => mpsc::TryRecvError::Disconnected,
        })
    };
    loop {
        match next {
            Ok(changed) => *stt = changed,
            Err(e) => return e == mpsc::TryRecvError::Empty,
        }
        next = changes.try_recv();
    }
}

const FRAME: usize = MIC_RATE as usize * 30 / 1000;
const START_FRAMES: usize = 3; // 90 ms of sound starts an utterance
const PREROLL_FRAMES: usize = 10; // keep 300 ms from before it started
const MIN_VOICED_FRAMES: usize = 8; // under 240 ms of sound is a click, not speech
const MAX_FRAMES: usize = 30_000 / 30; // Whisper's window is 30 s

enum Edge {
    Started,
    Ended(Vec<f32>),
    Dropped,
}

/// Finds where an utterance starts and ends by loudness, adapting to the room's noise floor.
struct Detector {
    threshold: f32,
    silence_frames: usize,
    frame: Vec<f32>,
    preroll: VecDeque<Vec<f32>>,
    floor: f32,
    run: usize,
    utterance: Option<Vec<f32>>,
    voiced: usize,
    quiet: usize,
}

impl Detector {
    fn new(stt: &Stt) -> Self {
        Detector {
            threshold: stt.threshold,
            silence_frames: (stt.silence_ms as usize / 30).max(1),
            frame: Vec::with_capacity(FRAME),
            preroll: VecDeque::new(),
            floor: 0.0,
            run: 0,
            utterance: None,
            voiced: 0,
            quiet: 0,
        }
    }

    fn reset(&mut self) {
        self.frame.clear();
        self.preroll.clear();
        self.utterance = None;
        (self.run, self.voiced, self.quiet) = (0, 0, 0);
    }

    fn push(&mut self, sample: f32) -> Option<Edge> {
        self.frame.push(sample);
        if self.frame.len() < FRAME {
            return None;
        }
        let frame = std::mem::replace(&mut self.frame, Vec::with_capacity(FRAME));
        let loudness = (frame.iter().map(|s| s * s).sum::<f32>() / FRAME as f32).sqrt();
        // The floor drops to any quieter frame at once and creeps up slowly, so a steady hum
        // stops counting as sound after a few seconds while speech never gets the chance to.
        self.floor = if loudness < self.floor { loudness } else { self.floor + (loudness - self.floor) * 0.002 };
        let loud = loudness > self.threshold.max(self.floor * 3.0);

        let Some(utterance) = self.utterance.as_mut() else {
            if loud {
                self.run += 1;
            } else {
                self.run = 0;
            }
            self.preroll.push_back(frame);
            if self.preroll.len() > PREROLL_FRAMES {
                self.preroll.pop_front();
            }
            if self.run < START_FRAMES {
                return None;
            }
            self.utterance = Some(self.preroll.drain(..).flatten().collect());
            (self.voiced, self.quiet, self.run) = (START_FRAMES, 0, 0);
            return Some(Edge::Started);
        };

        utterance.extend_from_slice(&frame);
        if loud {
            self.voiced += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        if self.quiet < self.silence_frames && utterance.len() < MAX_FRAMES * FRAME {
            return None;
        }
        let utterance = self.utterance.take().unwrap();
        let voiced = self.voiced;
        (self.voiced, self.quiet) = (0, 0);
        Some(if voiced >= MIN_VOICED_FRAMES { Edge::Ended(utterance) } else { Edge::Dropped })
    }
}

/// Mean word probability below which a segment is treated as a guess at noise.
const MIN_CONFIDENCE: f32 = 0.5;

struct Whisper {
    state: WhisperState,
    threads: i32,
    /// The names Whisper is told to expect: yours and the agents'.
    hint: String,
    _context: WhisperContext,
}

impl Whisper {
    fn load(model: &std::path::Path, stt: &Stt, hint: String) -> Result<Whisper> {
        whisper_rs::install_logging_hooks();
        // Flash attention keeps Whisper's buffers small: the GPU is shared with local models.
        let mut params = WhisperContextParameters::default();
        params.flash_attn(true);
        let context =
            WhisperContext::new_with_params(model, params).with_context(|| format!("loading {}", model.display()))?;
        let state = context.create_state()?;
        Ok(Whisper { state, threads: stt.threads, hint, _context: context })
    }

    fn run(&mut self, samples: &[f32], language: &str) -> Result<(String, String)> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_language(Some(language));
        params.set_no_context(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // Names Whisper would otherwise spell by ear ("Cloud"). On pure noise it sometimes
        // repeats this back, which `clean` drops.
        params.set_initial_prompt(&self.hint);
        self.state.full(params, samples)?;

        let mut text = String::new();
        for segment in self.state.as_iter() {
            // Noise makes Whisper guess: it says so itself through low word probabilities.
            let words = (0..segment.n_tokens()).filter_map(|i| segment.get_token(i));
            let (mut sum, mut count) = (0.0, 0);
            for word in words.filter(|w| w.to_str_lossy().is_ok_and(|t| !t.starts_with("[_"))) {
                sum += word.token_probability();
                count += 1;
            }
            let confidence = if count == 0 { 0.0 } else { sum / count as f32 };
            if segment.no_speech_probability() < 0.6 && confidence >= MIN_CONFIDENCE {
                text.push_str(&segment.to_str_lossy()?);
            }
        }
        let spoken = whisper_rs::get_lang_str(self.state.full_lang_id_from_state()).unwrap_or("").to_string();
        Ok((text, spoken))
    }
}

impl Transcriber for Whisper {
    fn transcribe(&mut self, samples: &[f32], allowed: &[String]) -> Result<String> {
        // Whisper rejects clips under a second; pad with silence.
        let mut padded = samples.to_vec();
        padded.resize(padded.len().max(MIC_RATE as usize * 11 / 10), 0.0);

        let text = match allowed {
            [] => self.run(&padded, "auto")?.0,
            [only] => self.run(&padded, only)?.0,
            _ => {
                let (text, spoken) = self.run(&padded, "auto")?;
                // Short clips are sometimes detected as a language you do not speak.
                if allowed.contains(&spoken) { text } else { self.run(&padded, &allowed[0])?.0 }
            }
        };
        Ok(clean(&text))
    }
}

/// Lines Whisper is known to invent from silence or noise, in English and Norwegian.
const INVENTED: [&str; 10] = [
    "thank you",
    "thanks for watching",
    "thank you for watching",
    "you",
    "bye",
    "takk for at du så på",
    "takk for at dere så på",
    "teksting av nicolai winther",
    "undertekster av ai-media",
    "takk",
];

fn clean(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let bare: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').collect();
    // "[BLANK_AUDIO]", "(music)" and the like.
    let noise = text.starts_with(['[', '(']) && text.ends_with([']', ')']);
    // "Meee! Meee! Meee!": the same word three times running is Whisper stuck on a noise.
    let words: Vec<&str> = bare.split_whitespace().collect();
    let stuck = words.windows(3).any(|w| w[0] == w[1] && w[1] == w[2]);
    // The name hint given to Whisper, echoed back with nothing else.
    let echo = words.len() <= 4 && words.contains(&"claude") && words.contains(&"gpt");
    if noise || stuck || echo || words.is_empty() || INVENTED.contains(&bare.trim()) {
        return String::new();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize, level: f32) -> Vec<f32> {
        (0..MIC_RATE as usize * ms / 1000).map(|i| if i % 2 == 0 { level } else { -level }).collect()
    }

    fn edges(detector: &mut Detector, samples: &[f32]) -> Vec<String> {
        samples
            .iter()
            .filter_map(|s| detector.push(*s))
            .map(|e| match e {
                Edge::Started => "started".to_string(),
                Edge::Dropped => "dropped".to_string(),
                Edge::Ended(u) => format!("ended {}ms", u.len() * 1000 / MIC_RATE as usize),
            })
            .collect()
    }

    #[test]
    fn listening_ends_once_nothing_can_change_it() {
        let (send, changes) = mpsc::channel();
        let mut stt = Stt::default();
        assert!(current(&changes, &mut stt, Duration::ZERO));
        send.send(Stt { silence_ms: 1, ..Stt::default() }).unwrap();
        send.send(Stt { silence_ms: 2, ..Stt::default() }).unwrap();
        assert!(current(&changes, &mut stt, Duration::from_millis(1)));
        assert_eq!(stt.silence_ms, 2, "the last one sent counts");
        drop(send);
        assert!(!current(&changes, &mut stt, Duration::from_millis(1)));
        assert!(!current(&changes, &mut stt, Duration::ZERO));

        // Turned off while the one before was still going: it ends without loading a model.
        let (send, changes) = mpsc::channel();
        let before = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(50)));
        let config = Config { base: "nowhere".into(), ..Config::default() };
        drop(send);
        let said = Arc::new(AtomicBool::new(false));
        let told = said.clone();
        let heard = move |_| told.store(true, Ordering::Relaxed);
        listen(&config, Ear::default(), changes, Some(before), heard).join().unwrap();
        assert!(!said.load(Ordering::Relaxed), "no model was looked for");
    }

    #[test]
    fn a_lost_microphone_is_looked_for_while_the_call_wants_it() {
        let tries = AtomicU32::new(0);
        let third = || {
            anyhow::ensure!(tries.fetch_add(1, Ordering::Relaxed) == 2, "none");
            Ok(())
        };
        assert!(reopened(third, || true, PATIENCE).is_ok());
        let none = || -> Result<()> { anyhow::bail!("none") };
        assert!(reopened(none, || false, PATIENCE).is_err(), "the call is over");
        assert!(reopened(none, || true, Duration::ZERO).is_err(), "patience is");
    }

    #[test]
    fn speech_ends_after_the_configured_silence() {
        let mut d = Detector::new(&Stt::default());
        let mut audio = tone(600, 0.001);
        audio.extend(tone(1500, 0.2));
        audio.extend(tone(600, 0.001));
        assert_eq!(edges(&mut d, &audio), ["started"]);
        // 900 ms of silence closes it; the clip includes the pre-roll and the trailing silence.
        let out = edges(&mut d, &tone(400, 0.001));
        assert_eq!(out.len(), 1);
        assert!(out[0].starts_with("ended 2"), "{out:?}");
    }

    #[test]
    fn a_short_pause_does_not_split_the_utterance() {
        let mut d = Detector::new(&Stt::default());
        let mut audio = tone(800, 0.2);
        audio.extend(tone(600, 0.001));
        audio.extend(tone(800, 0.2));
        assert_eq!(edges(&mut d, &audio), ["started"]);
    }

    #[test]
    fn clicks_and_steady_noise_are_not_speech() {
        let mut d = Detector::new(&Stt::default());
        let mut audio = tone(300, 0.001);
        audio.extend(tone(120, 0.3));
        audio.extend(tone(1200, 0.001));
        assert_eq!(edges(&mut d, &audio), ["started", "dropped"]);
        // A constant hum raises the floor instead of holding the mic open forever.
        let mut d = Detector::new(&Stt::default());
        let out = edges(&mut d, &tone(60_000, 0.02));
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(out[1].starts_with("ended") && out[1].len() <= "ended 9999ms".len(), "{out:?}");
    }

    #[test]
    fn invented_lines_are_dropped() {
        let stuck = "Pffft! Meeeeee! Meeeeee! Meeeeee! Meeeeee!";
        for text in [
            "",
            " Thank you. ",
            "[BLANK_AUDIO]",
            "(music)",
            "Teksting av Nicolai Winther",
            "...",
            "Takk.",
            stuck,
            "Adda, Claude, GPT.",
            "Ada, Claude, GPT, Grok.",
        ] {
            assert_eq!(clean(text), "", "{text:?}");
        }
        assert_eq!(clean("  Thank you,  Claude. "), "Thank you, Claude.");
    }
}
