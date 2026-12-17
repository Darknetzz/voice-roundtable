//! The call without a window: the turn rules wired to the microphone, the models and the
//! voices. A window owns one `Engine`, calls `tick` and draws what it finds.

use crate::attach::{self, Upload};
use crate::backend::{self, Backend, Prompt, Source, Uses};
use crate::config::{self, Agent, Config, Connectors, Providers, Seat};
use crate::handoff;
use crate::history::{self, Summary};
use crate::project::Project;
use crate::stt::{self, Heard};
use crate::turns::{Action, Phase, Turns, Used, Who};
use crate::{audio, tts};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum Event {
    Mic(Heard),
    Reply {
        id: u64,
        result: Result<backend::Answer, String>,
        /// The tools it used on the way.
        used: Vec<Used>,
    },
    Spoken {
        id: u64,
    },
    VoiceFailed {
        id: u64,
        why: String,
    },
    /// A voice preview ended; `problem` is why it could not be played.
    Previewed {
        id: u64,
        problem: Option<String>,
    },
    /// The voices finished loading; `Some` carries why they could not.
    Voices(Option<String>),
    /// A call's chime finished playing, or could not be played.
    Chimed,
    /// Work handed to a code agent ended: the task's line, in the conversation of that `era`.
    Worked {
        era: u64,
        index: usize,
        project: String,
        result: Result<handoff::Report, String>,
    },
}

/// Work for the voice thread.
enum Voicing {
    Say {
        id: u64,
        who: Who,
        text: String,
        cancel: Arc<AtomicBool>,
    },
    /// Play a sample of a voice being tried out in Settings, even with sound muted.
    Preview {
        id: u64,
        seat: Seat,
        cancel: Arc<AtomicBool>,
    },
    /// Settings changed: load the voices again.
    Reload(Box<Config>),
    /// The chime of a call starting or ending.
    Chime(tts::Audio),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mic {
    Loading,
    Waiting,
    Hearing,
    Transcribing,
    Broken,
}

/// What colours the activity bars.
#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// The assistant that has the floor, in its colour.
    Seat([u8; 3]),
    /// You, heard at the microphone.
    Voice,
    Idle,
    Muted,
}

/// The activity bars: their colour, whether they move, and how far from the middle they are
/// lit (0 to 1).
#[derive(Clone, Copy, PartialEq, Serialize)]
pub struct Activity {
    pub tone: Tone,
    pub moving: bool,
    pub height: f32,
}

/// Wakes the window when something happened that it should show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Engine {
    pub config: Config,
    pub turns: Turns,
    /// Files attached to the message being typed, sent with it.
    pub attached: Vec<Upload>,
    events: Receiver<Event>,
    send: Sender<Event>,
    wake: Wake,
    /// Where each agent's replies come from, as found at startup, indexed like `Agent::ALL`.
    sources: [Result<Source, String>; Agent::ALL.len()],
    providers: Providers,
    /// Everyone who is or was in the conversation on screen, as they are in it: a seat is copied
    /// from the settings when it joins and is the conversation's own from then on.
    pub cast: Vec<Seat>,
    /// The seats taking part, each with its agent's CLI set up for it.
    seated: Vec<Seated>,
    connectors: Connectors,
    /// The connectors that are on in the conversation on screen, by name. A seat uses those of
    /// them it has a table for, unless it goes without (`Seat::without`).
    pub on: Vec<String>,
    /// The code projects the seats in the conversation on screen may read.
    pub projects: Vec<Project>,
    /// Character mode: its seats play characters in a scene, not AI assistants in a call.
    pub character: bool,
    /// Counts the conversations put on screen, so work that ends in another is told apart.
    era: u64,
    /// The tasks running in the conversation on screen, by line, and what stops each.
    running: Vec<(usize, Arc<AtomicBool>)>,
    voicing: Sender<Voicing>,
    listening: Sender<config::Stt>,
    /// Set to abandon the request or speech in flight; replaced after every use.
    cancel: Arc<AtomicBool>,
    /// True during a call. The microphone is only opened while it is.
    live: Arc<AtomicBool>,
    /// Within a call, the microphone thread only listens while this is true.
    mic_open: Arc<AtomicBool>,
    pub mic_on: bool,
    /// The mic was muted by muting sound, not by hand.
    mic_follows_sound: bool,
    pub mic: Mic,
    /// Off means replies appear as text only.
    sound_on: Arc<AtomicBool>,
    /// Speaker volume in percent, read by the player as it plays.
    volume: Arc<AtomicU32>,
    voices_ready: bool,
    /// What the loaded voices were made from.
    voiced: Voiced,
    /// The room keeps ringing briefly after playback; the mic stays shut until then.
    quiet_until: Instant,
    /// Loudness at the microphone, written by the listening thread (the bits of an `f32`).
    mic_level: Arc<AtomicU32>,
    /// Loudness of what the speaker plays, written by the player (the bits of an `f32`).
    out_level: Arc<AtomicU32>,
    /// The voice preview that is playing, and what the page calls the seat it is for; the mic
    /// stays shut until it ends.
    pub previewing: Option<(u64, String)>,
    previews: u64,
    /// Chimes sent to the voice thread and not yet played; the mic stays shut until they are.
    chiming: usize,
    /// Set to stop the preview; replaced for each one.
    preview_cancel: Arc<AtomicBool>,
    /// The saved conversations, newest first.
    pub history: Vec<Summary>,
    /// The conversation on screen, once it has been given a file.
    pub current: Option<u64>,
    /// Line count and last line's length when the conversation was last written.
    saved: Written,
    /// Lines before this one are not given a time: those of a file from before lines kept one.
    stamped: usize,
}

/// The loudness of a voice at which the activity bars reach the edges.
const SPEAKER_FULL: f32 = 0.2;

/// What the voices are made from: each seat in the conversation with its engine, voice and
/// speed, and where Kokoro's files are.
type Voiced = (Vec<(String, String, String, f32)>, config::Kokoro);

/// Lines, the last line's length, who is in the conversation, what they are there, the
/// connectors that are on and the projects, as last written to its file.
type Written = (usize, usize, Vec<Who>, Vec<Seat>, Vec<String>, Vec<Project>, bool);

/// A connector as it stands in the conversation on screen.
pub struct Connected {
    pub name: String,
    pub on: bool,
    /// The seats in the conversation that have a table for it, and whether each uses it.
    pub seats: Vec<(Who, bool)>,
}

/// The settings as the voice thread reads them: its seats are the ones in the conversation.
fn voicing(config: &Config, cast: &[Seat], roster: &[Who]) -> Config {
    let seat = |who: &Who| cast.iter().find(|seat| seat.who() == *who).cloned();
    let seats = roster.iter().filter_map(seat).map(|seat| Seat { enabled: true, ..seat }).collect();
    Config { seats, ..config.clone() }
}

fn voiced(voicing: &Config) -> Voiced {
    let seat = |s: &Seat| (s.name.clone(), s.engine.clone(), s.voice.clone(), s.speed);
    (voicing.seats.iter().filter(|s| s.enabled).map(seat).collect(), voicing.kokoro.clone())
}

/// A seat taking part: where its replies come from, or why they cannot, the names of the
/// MCP servers it may use and of the projects it may read.
struct Seated {
    who: Who,
    backend: Result<Arc<dyn Backend>, String>,
    connectors: Vec<String>,
    projects: Vec<String>,
}

/// What the seats' backends are made from.
struct Tables<'a> {
    sources: &'a [Result<Source, String>; Agent::ALL.len()],
    connectors: &'a Connectors,
    providers: &'a Providers,
    /// The connectors that are on in the conversation.
    on: &'a [String],
    projects: &'a [Project],
}

impl Tables<'_> {
    /// Whether a seat's replies come from a server that takes no tools.
    fn toolless(&self, seat: &Seat) -> bool {
        let api = matches!(self.sources[seat.agent as usize], Ok(Source::Api));
        api && self.providers.for_seat(seat).is_some_and(|provider| provider.tools == config::Tools::None)
    }

    /// Names of the MCP servers a seat may use, and is told of: none at a server that takes no tools.
    fn allowed(&self, seat: &Seat) -> Vec<String> {
        if self.toolless(seat) {
            return Vec::new();
        }
        self.connectors.for_seat(seat, self.on).into_iter().map(|c| c.name).collect()
    }

    /// Names of the projects a seat may read, and is told of: none at a server that takes no tools.
    fn readable(&self, seat: &Seat) -> Vec<String> {
        if self.toolless(seat) {
            return Vec::new();
        }
        self.projects.iter().map(|p| p.name.clone()).collect()
    }

    /// Names of the MCP servers a seat could use: those with a table for it, on or not.
    fn open(&self, seat: &Seat) -> Vec<String> {
        if self.toolless(seat) {
            return Vec::new();
        }
        self.connectors.open_to(seat).into_iter().map(|c| c.name).collect()
    }
}

fn seated(tables: Tables, config: &Config, cast: &[Seat], roster: &[Who]) -> Vec<Seated> {
    let seat = |seat: &Seat| {
        let mcp = tables.connectors.for_seat(seat, tables.on);
        let (connectors, projects) = (tables.allowed(seat), tables.readable(seat));
        let backend = tables.sources[seat.agent as usize].clone().and_then(|source| {
            let plugins = crate::plugin::on(config);
            let (timeout, projects) = (config.request_timeout_secs, tables.projects);
            let backend = source.for_seat(seat, timeout, mcp, projects, &plugins, tables.providers);
            backend.map_err(|e| format!("{e:#}"))
        });
        Seated { who: seat.who(), connectors, projects, backend }
    };
    roster.iter().filter_map(|who| cast.iter().find(|seat| seat.who() == *who)).map(seat).collect()
}

impl Engine {
    pub fn new(config: Config, wake: Wake) -> Engine {
        let (send, events) = mpsc::channel();
        let live = Arc::new(AtomicBool::new(false));
        let mic_open = Arc::new(AtomicBool::new(false));
        let sound_on = Arc::new(AtomicBool::new(config.sound));
        let volume = Arc::new(AtomicU32::new(config.volume));
        let mic_level = Arc::new(AtomicU32::new(0));
        let out_level = Arc::new(AtomicU32::new(0));

        let (listening, changes) = mpsc::channel();
        let (notify, woken) = (send.clone(), wake.clone());
        stt::listen(&config, live.clone(), mic_open.clone(), mic_level.clone(), changes, move |heard| {
            let _ = notify.send(Event::Mic(heard));
            woken();
        });

        let (voicing, jobs) = mpsc::channel();
        let (notify, woken, settings, loudness, played) =
            (send.clone(), wake.clone(), config.clone(), volume.clone(), out_level.clone());
        let (sound, calling) = (sound_on.clone(), live.clone());
        // Replies are heard only in a call with sound on; otherwise they are text alone.
        let audible = move || sound.load(Ordering::Relaxed) && calling.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            speak(settings, jobs, &audible, loudness, played, |event| {
                let _ = notify.send(event);
                woken();
            })
        });

        // A conversation starts with nobody in it: seats are added from the bar above it.
        let mut turns = Turns::new(config.reply_cap, Vec::new());
        turns.set_me(&config.me());
        let connectors = Connectors::load(&config.base).unwrap_or_else(|e| {
            turns.note(&format!("Connectors are off: {e:#}"));
            Connectors::default()
        });
        let providers = Providers::load(&config.base).unwrap_or_else(|e| {
            turns.note(&format!("Providers are off: {e:#}"));
            Providers::default()
        });
        let sources = Agent::ALL.map(|agent| Source::of(agent).map_err(|e| format!("{e:#}")));
        let on = connectors.defaults();
        let tables =
            Tables { sources: &sources, connectors: &connectors, providers: &providers, on: &on, projects: &[] };
        let cast: Vec<Seat> = Vec::new();
        let seated = seated(tables, &config, &cast, turns.seats());
        let folder = config.path("conversations".as_ref());
        history::adopt(&folder, &config.seats, &on);
        for seat in &seated {
            if let Err(problem) = &seat.backend {
                turns.note(&format!("{} cannot join: {problem}", seat.who.name()));
            }
        }
        Engine {
            history: history::list(&folder),
            current: None,
            saved: written(&turns, &cast, &on, &[], false),
            stamped: 0,
            attached: Vec::new(),
            cast,
            on,
            projects: Vec::new(),
            character: false,
            era: 0,
            running: Vec::new(),
            previewing: None,
            previews: 0,
            chiming: 0,
            preview_cancel: Arc::new(AtomicBool::new(false)),
            live,
            turns,
            events,
            send,
            wake,
            seated,
            connectors,
            sources,
            providers,
            voicing,
            listening,
            cancel: Arc::new(AtomicBool::new(false)),
            mic_open,
            mic_on: config.mic,
            // Both off at start: take it that muting sound muted the mic.
            mic_follows_sound: !config.mic && !config.sound,
            mic: Mic::Loading,
            sound_on,
            volume,
            voices_ready: false,
            voiced: voiced(&config),
            quiet_until: Instant::now(),
            mic_level,
            out_level,
            config,
        }
    }

    fn act(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Silence => {
                    self.cancel.store(true, Ordering::Relaxed);
                    self.cancel = Arc::new(AtomicBool::new(false));
                }
                Action::Ask { id, who, solo } => self.ask(id, who, solo),
                Action::Speak { id, who, text } => {
                    let _ = self.voicing.send(Voicing::Say { id, who, text, cancel: self.cancel.clone() });
                }
            }
        }
    }

    fn ask(&mut self, id: u64, who: Who, solo: bool) {
        let seat = self.seated.iter().find(|seat| seat.who == who);
        let (backend, connectors, projects) = match seat.map(|seat| (&seat.backend, &seat.connectors, &seat.projects)) {
            Some((Ok(backend), connectors, projects)) => (backend.clone(), connectors, projects),
            Some((Err(why), ..)) => {
                let _ = self.send.send(Event::Reply { id, result: Err(why.clone()), used: Vec::new() });
                return;
            }
            None => {
                let _ = self.send.send(Event::Reply { id, result: Err("not at the table".into()), used: Vec::new() });
                return;
            }
        };
        let others: Vec<Who> = self.turns.seats().iter().copied().filter(|w| *w != who).collect();
        let system = backend::system_prompt(
            who,
            self.turns.me(),
            &others,
            solo,
            &self.config.reply_language,
            &self.config.about,
            connectors,
            projects,
            self.turns.brief(),
            &self.instructions_for(who),
            self.character,
            self.seat_of(who).is_some_and(|seat| seat.files),
        );
        let text = self.turns.prompt(who);
        let reads = self.seat_of(who).is_some_and(|seat| seat.files);
        let names = self.turns.files_for(who, attach::MAX_SENT, reads);
        let files = self.current.map(|id| attach::folder(&self.folder(), id));
        let (send, wake, cancel) = (self.send.clone(), self.wake.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let uses = Uses::default();
            // Read here, off the window's thread: images and PDFs can be large.
            let files = files.map(|dir| attach::load(&dir, &names)).unwrap_or_default();
            let prompt = Prompt { text, files };
            let result = backend.reply(&system, &prompt, &cancel, &uses).map_err(|e| format!("{e:#}"));
            if !cancel.load(Ordering::Relaxed) {
                let used = std::mem::take(&mut *uses.lock().unwrap_or_else(|e| e.into_inner()));
                let _ = send.send(Event::Reply { id, result, used });
                wake();
            }
        });
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Reply { id, result: Ok(answer), used } => {
                self.turns.used(id, &used);
                let (text, files, refused) = self.files_in(id, answer.text);
                let actions = self.turns.replied_thinking(id, &text, files, &answer.thought);
                for why in refused {
                    self.turns.note(&why);
                }
                self.act(actions);
            }
            Event::Reply { id, result: Err(why), used } => {
                self.turns.used(id, &used);
                let actions = self.turns.failed(id, &why);
                self.act(actions);
            }
            Event::VoiceFailed { id, why } => {
                let actions = self.turns.failed(id, &why);
                self.act(actions);
            }
            Event::Spoken { id } => {
                self.quiet_until = Instant::now() + Duration::from_millis(400);
                let actions = self.turns.spoken(id);
                self.act(actions);
            }
            Event::Previewed { id, problem } => {
                if self.previewing.as_ref().is_some_and(|(playing, _)| *playing == id) {
                    self.hush();
                }
                if let Some(why) = problem {
                    self.turns.note(&format!("Voice preview failed: {why}"));
                }
            }
            Event::Worked { era, index, project, result } => {
                if era != self.era {
                    let how = match &result {
                        Ok(report) => format!("ended: {}", report.text),
                        Err(why) => format!("failed: {why}"),
                    };
                    self.turns.note(&format!("Work for {project} in another conversation {how}"));
                    return;
                }
                self.running.retain(|(at, _)| *at != index);
                let actions = match result {
                    Ok(report) => {
                        // The next hand-off goes on where this one left off.
                        if let Some(p) = self.projects.iter_mut().find(|p| p.name == project)
                            && report.session.is_some()
                        {
                            p.session = report.session;
                            p.fork = false;
                        }
                        self.turns.worked(index, &report.text, true)
                    }
                    Err(why) => self.turns.worked(index, &why, false),
                };
                self.act(actions);
            }
            Event::Chimed => {
                self.chiming = self.chiming.saturating_sub(1);
                self.quiet_until = Instant::now() + Duration::from_millis(400);
            }
            Event::Voices(problem) => {
                self.voices_ready = true;
                if let Some(why) = problem {
                    self.turns.note(&format!("No voices, replies will be text only: {why}"));
                }
            }
            Event::Mic(heard) => match heard {
                Heard::Ready | Heard::Nothing => self.mic = Mic::Waiting,
                Heard::Speaking => self.mic = Mic::Hearing,
                Heard::Working => self.mic = Mic::Transcribing,
                Heard::Text(text) => {
                    self.mic = Mic::Waiting;
                    // Checked again here: the mic may have been shut while this was transcribing.
                    if self.mic_open.load(Ordering::Relaxed) {
                        let actions = self.turns.heard(&text);
                        self.act(actions);
                    }
                }
                Heard::Failed(why) => {
                    self.mic = Mic::Broken;
                    self.mic_on = false;
                    self.end_call();
                    self.turns.note(&format!("Microphone unavailable, typing still works: {why}"));
                }
            },
        }
    }

    /// Take in what the microphone, the models and the voices reported since last time.
    pub fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
    }

    /// Open or shut the microphone, and say how long until it may open again after speech.
    ///
    /// The mic is shut while an assistant speaks and for a moment after, so they never hear
    /// themselves. It stays open while one is thinking so you can keep talking.
    pub fn gate(&mut self) -> Option<Duration> {
        let now = Instant::now();
        let speaking = matches!(self.turns.phase(), Phase::Speaking(_));
        let live = self.live.load(Ordering::Relaxed);
        let clear = !speaking && self.previewing.is_none() && self.chiming == 0 && now >= self.quiet_until;
        self.mic_open.store(live && self.mic_on && clear, Ordering::Relaxed);
        (now < self.quiet_until).then(|| self.quiet_until - now)
    }

    /// One round for a window that has nothing to do in between: `drain`, `keep`, `gate`.
    pub fn tick(&mut self) -> Option<Duration> {
        self.drain();
        self.keep();
        self.gate()
    }

    /// You typed something, with the files attached to it.
    pub fn say(&mut self, text: &str) {
        let Some(names) = self.keep_files() else { return };
        let actions = self.turns.typed_with(text, names);
        self.act(actions);
    }

    /// You wrote to one seat alone, with the files attached: only that seat is sent them. With
    /// `answer` it is asked to answer, privately.
    pub fn tell(&mut self, name: &str, text: &str, answer: bool) {
        let Some(names) = self.keep_files() else { return };
        let actions = self.turns.tell_with(Who::new(name), text, answer, names);
        self.act(actions);
    }

    /// Attach a file to the message being typed. Refused past `attach::MAX_FILES`.
    pub fn attach(&mut self, upload: Upload) -> Result<(), String> {
        if self.attached.len() >= attach::MAX_FILES {
            return Err(format!("A message takes {} files at most", attach::MAX_FILES));
        }
        self.attached.push(upload);
        Ok(())
    }

    /// Keep the attached files with the conversation, which gets its id now if it had none.
    /// None if that failed: the files stay attached, and the note says why.
    fn keep_files(&mut self) -> Option<Vec<String>> {
        if self.attached.is_empty() {
            return Some(Vec::new());
        }
        let id = *self.current.get_or_insert_with(history::now);
        match attach::store(&attach::folder(&self.folder(), id), &self.attached) {
            Ok(names) => {
                self.attached.clear();
                Some(names)
            }
            Err(e) => {
                self.turns.note(&format!("The files were not attached: {e:#}"));
                None
            }
        }
    }

    /// The files a reply hands over, from a seat that may: taken out of its text and kept with
    /// the conversation. Returns the rest of the text, the kept names, and notes on any left out.
    fn files_in(&mut self, id: u64, text: String) -> (String, Vec<String>, Vec<String>) {
        let Some(who) = self.turns.asked(id).filter(|who| self.seat_of(*who).is_some_and(|seat| seat.files)) else {
            return (text, Vec::new(), Vec::new());
        };
        let (rest, files, mut refused) = attach::take_files(&text);
        if files.is_empty() {
            return (rest, Vec::new(), refused);
        }
        let id = *self.current.get_or_insert_with(history::now);
        let names = match attach::store(&attach::folder(&self.folder(), id), &files) {
            Ok(names) => names,
            Err(e) => {
                refused.push(format!("{}'s files were not kept: {e:#}", who.name()));
                Vec::new()
            }
        };
        (rest, names, refused)
    }

    /// Where a file of the conversation on screen is kept, if it is.
    pub fn file_path(&self, name: &str) -> Option<PathBuf> {
        let path = attach::folder(&self.folder(), self.current?).join(attach::clean_name(name));
        path.is_file().then_some(path)
    }

    /// Send a waiting message now, cutting off whoever has the floor.
    pub fn send_now(&mut self, index: usize) {
        let actions = self.turns.send_now(index);
        self.act(actions);
    }

    /// Try a failed turn again, by its line, once the floor is free.
    pub fn retry(&mut self, index: usize) {
        let actions = self.turns.retry(index);
        self.act(actions);
    }

    /// Stop whoever is thinking or speaking.
    pub fn cut(&mut self) {
        let actions = self.turns.cut();
        self.act(actions);
    }

    pub fn live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }

    /// Start a call, with the rising chime before the mic opens. Refused with nobody at the
    /// table or no microphone.
    pub fn start_call(&mut self) {
        if self.live() || self.turns.seats().is_empty() || self.mic == Mic::Broken {
            return;
        }
        self.chime(true);
        self.live.store(true, Ordering::Relaxed);
    }

    /// Close the mic and the sound, then play the falling chime. A reply in progress carries
    /// on, as text.
    pub fn end_call(&mut self) {
        if !self.live.swap(false, Ordering::Relaxed) {
            return;
        }
        self.mic_open.store(false, Ordering::Relaxed);
        self.chime(false);
    }

    /// Play a call's chime through the voices' speaker, unless sound is muted.
    fn chime(&mut self, rising: bool) {
        if self.sound() && self.voicing.send(Voicing::Chime(audio::chime(rising))).is_ok() {
            self.chiming += 1;
        }
    }

    pub fn sound(&self) -> bool {
        self.sound_on.load(Ordering::Relaxed)
    }

    /// Replies are heard: in a call, with sound on. Outside a call they are text only.
    pub fn audible(&self) -> bool {
        self.live() && self.sound()
    }

    /// Mute or unmute the microphone by hand.
    pub fn set_mic(&mut self, on: bool) {
        self.mic_on = on;
        self.mic_follows_sound = false;
        self.remember_switches();
    }

    /// Muting sound mutes the mic with it; sound coming back unmutes the mic only if that is
    /// what muted it.
    pub fn set_sound(&mut self, on: bool) {
        self.sound_on.store(on, Ordering::Relaxed);
        if !on && self.mic_on {
            self.mic_on = false;
            self.mic_follows_sound = true;
        } else if on && self.mic_follows_sound {
            self.mic_on = self.mic != Mic::Broken;
            self.mic_follows_sound = false;
        }
        self.remember_switches();
    }

    /// Speaker volume in percent, heard at once and not saved.
    pub fn set_volume(&self, percent: u32) {
        self.volume.store(percent, Ordering::Relaxed);
    }

    /// Play a sample of a voice as set up in the settings window, in place of any other
    /// preview. `key` is what the page calls the seat.
    pub fn preview(&mut self, key: String, seat: Seat) {
        self.hush();
        self.previews += 1;
        self.previewing = Some((self.previews, key));
        let job = Voicing::Preview { id: self.previews, seat, cancel: self.preview_cancel.clone() };
        let _ = self.voicing.send(job);
    }

    /// Stop the voice preview, if one is playing.
    pub fn hush(&mut self) {
        self.preview_cancel.store(true, Ordering::Relaxed);
        self.preview_cancel = Arc::new(AtomicBool::new(false));
        if self.previewing.take().is_some() {
            self.quiet_until = Instant::now() + Duration::from_millis(400);
        }
    }

    /// Where the conversations are kept.
    pub fn folder(&self) -> PathBuf {
        self.config.path("conversations".as_ref())
    }

    /// Give the lines added since the last tick the time now. `turns` keeps no clock.
    fn stamp(&mut self) {
        let lines = &mut self.turns.lines;
        let from = self.stamped.min(lines.len());
        let mut now = None;
        for line in lines[from..].iter_mut().filter(|line| line.at.is_none()) {
            line.at = Some(*now.get_or_insert_with(history::now));
        }
        self.stamped = lines.len();
    }

    /// Write the conversation to its file if it changed since it was last written.
    pub fn keep(&mut self) {
        self.stamp();
        let now = self.written();
        if now == self.saved {
            return;
        }
        self.saved = now;
        let id = self.current.unwrap_or_else(history::now);
        let listed = self.history.iter().find(|s| s.id == id);
        let archived = listed.is_some_and(|s| s.archived);
        let name = listed.filter(|s| s.named).map(|s| s.title.clone());
        let kept = history::Kept {
            lines: &self.turns.lines,
            seats: self.turns.seats(),
            cast: &self.cast,
            connectors: &self.on,
            projects: &self.projects,
            character: self.character,
        };
        match history::save(&self.folder(), id, kept, archived, name.as_deref()) {
            Ok(Some(summary)) => {
                self.current = Some(id);
                match self.history.iter_mut().find(|s| s.id == id) {
                    Some(listed) => *listed = summary,
                    None => self.history.insert(0, summary),
                }
            }
            Ok(None) => {}
            Err(e) => {
                self.turns.note(&format!("This conversation was not saved: {e:#}"));
                self.saved = self.written();
            }
        }
    }

    fn tables(&self) -> Tables<'_> {
        let (sources, connectors, providers) = (&self.sources, &self.connectors, &self.providers);
        Tables { sources, connectors, providers, on: &self.on, projects: &self.projects }
    }

    fn written(&self) -> Written {
        written(&self.turns, &self.cast, &self.on, &self.projects, self.character)
    }

    /// Set the seats in the conversation up to answer and to speak. `was` is who was in it
    /// before: only a newcomer that cannot join is worth a note.
    fn reseat(&mut self, was: &[Who]) {
        self.seated = seated(self.tables(), &self.config, &self.cast, self.turns.seats());
        for seat in self.seated.iter().filter(|seat| !was.contains(&seat.who)) {
            if let Err(problem) = &seat.backend {
                self.turns.note(&format!("{} cannot join: {problem}", seat.who.name()));
            }
        }
        // Only what the voices are made from: new instructions do not load them again.
        let voicing = voicing(&self.config, &self.cast, self.turns.seats());
        let now = voiced(&voicing);
        if now != self.voiced {
            self.voiced = now;
            self.voices_ready = false;
            let _ = self.voicing.send(Voicing::Reload(Box::new(voicing)));
        }
    }

    /// Put these seats at the table, with no word of it in the conversation.
    fn seat(&mut self, roster: Vec<Who>) {
        let was = self.turns.seats().to_vec();
        let actions = self.turns.set_seats(roster);
        self.act(actions);
        self.reseat(&was);
    }

    /// The seat somebody has in the conversation on screen.
    pub fn seat_of(&self, who: Who) -> Option<&Seat> {
        self.cast.iter().find(|seat| seat.who() == who)
    }

    /// A seat's colour in the window: grey for somebody the conversation does not know.
    pub fn colour_of(&self, who: Who) -> [u8; 3] {
        self.seat_of(who).map_or([200, 200, 200], |seat| seat.colour)
    }

    /// What You wrote for every model, then what you wrote for this seat in this conversation.
    fn instructions_for(&self, who: Who) -> String {
        self.instructions_with(self.seat_of(who))
    }

    fn instructions_with(&self, seat: Option<&Seat>) -> String {
        [self.config.instructions.as_str(), seat.map_or("", |seat| &seat.instructions)]
            .map(|text| text.trim())
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// What the seat at this place in the cast is told when nobody is named, with `draft` as
    /// its settings: the others are those in the conversation now, as in `ask`.
    pub fn told(&self, place: usize, draft: &Seat) -> Option<String> {
        let was = self.cast.get(place)?.who();
        let others: Vec<Who> = self.turns.seats().iter().copied().filter(|w| *w != was).collect();
        Some(backend::system_prompt(
            draft.who(),
            self.turns.me(),
            &others,
            false,
            &self.config.reply_language,
            &self.config.about,
            &self.connectors_for(draft),
            &self.tables().readable(draft),
            self.turns.brief(),
            &self.instructions_with(Some(draft)),
            self.character,
            draft.files,
        ))
    }

    /// Give the conversation on screen a seat of its own, copied from the one of this name in
    /// the settings, unless that one is hidden. If the name is taken here it gets a number,
    /// "Claude 2", or the name and voice the settings say (`config::recast`).
    pub fn add(&mut self, name: &str) {
        let Some(seat) = self.config.seat(Who::new(name)).filter(|seat| self.providers.offered(seat)).cloned() else {
            return;
        };
        let mut taken: Vec<String> = crate::turns::reserved(self.turns.me());
        taken.extend(self.cast.iter().map(|seat| seat.who().tag()));
        let here: Vec<&Seat> = self.turns.seats().iter().filter_map(|who| self.seat_of(*who)).collect();
        let roll = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0u8);
        let (name, voice) = config::recast(&seat, &here, &taken, &self.config.voices(), &self.config.auto, roll);
        let colour = if self.config.auto.colour { config::random_colour(&here, roll) } else { seat.colour };
        self.cast.push(Seat { name: name.clone(), voice, colour, enabled: true, ..seat });
        self.join(&name);
    }

    /// Change the seats of the conversation on screen: `seats` is its cast, edited, in the same
    /// order. A seat that a line names keeps its name. Returns the names as they now are.
    pub fn edit(&mut self, seats: Vec<Seat>) -> Vec<String> {
        let was = self.turns.seats().to_vec();
        let mut roster = was.clone();
        if seats.len() == self.cast.len() {
            for (i, new) in seats.into_iter().enumerate() {
                let old = self.cast[i].who();
                let mut taken: Vec<String> = crate::turns::reserved(self.turns.me());
                taken.extend(self.cast.iter().filter(|seat| seat.who() != old).map(|seat| seat.who().tag()));
                let name = config::plain_name(&new.name);
                let free = !name.is_empty() && !taken.contains(&crate::turns::tag(&name));
                let name = if free && !self.turns.names(old) { name } else { self.cast[i].name.clone() };
                self.cast[i] = Seat { name, enabled: true, ..new };
                let now = self.cast[i].who();
                roster.iter_mut().filter(|who| **who == old).for_each(|who| *who = now);
            }
            let actions = self.turns.set_seats(roster);
            self.act(actions);
            // Also when nobody was renamed: a model or a voice may have changed.
            self.reseat(&was);
        }
        self.cast.iter().map(|seat| seat.name.clone()).collect()
    }

    /// Seat those in the conversation on screen in this order, which is who answers first when
    /// nobody is named. A reply under way carries on, and nothing is loaded again.
    pub fn order(&mut self, names: &[String]) {
        let roster: Vec<Who> = names.iter().map(|name| Who::new(name)).collect();
        if self.turns.reorder(roster) {
            let at = |who: Who| self.turns.seats().iter().position(|seat| *seat == who);
            let mut seated = std::mem::take(&mut self.seated);
            seated.sort_by_key(|seat| at(seat.who));
            self.seated = seated;
        }
    }

    /// Bring back somebody who left the conversation on screen. Once somebody has spoken, the
    /// conversation says so.
    pub fn join(&mut self, name: &str) {
        let who = Who::new(name);
        let was = self.turns.seats().to_vec();
        if self.seat_of(who).is_none() || was.contains(&who) || was.len() >= self.config.max_seats {
            return;
        }
        if self.turns.said() {
            self.turns.join(who);
            self.reseat(&was);
        } else {
            self.seat(was.into_iter().chain([who]).collect());
        }
    }

    /// Take a seat out of the conversation on screen.
    pub fn leave(&mut self, name: &str) {
        let who = Who::new(name);
        let was = self.turns.seats().to_vec();
        if !was.contains(&who) {
            return;
        }
        if self.turns.said() {
            let actions = self.turns.leave(who);
            self.act(actions);
            self.reseat(&was);
        } else {
            // Nothing said yet: it was never here.
            self.cast.retain(|seat| seat.who() != who);
            self.seat(was.into_iter().filter(|seat| *seat != who).collect());
        }
        // No call with nobody at the table.
        if self.turns.seats().is_empty() {
            self.end_call();
        }
    }

    /// Set the instructions for the conversation on screen, which every seat in it is given
    /// from its next reply on.
    pub fn brief(&mut self, text: &str) {
        self.turns.set_brief(text);
    }

    /// Turn character mode on or off for the conversation on screen, from the next reply on.
    /// It leaves no line: the system prompt says what each seat is.
    pub fn set_character(&mut self, on: bool) {
        self.character = on;
    }

    /// Start afresh, with nobody in the conversation yet. A call that is running carries on in
    /// the new one.
    pub fn new_conversation(&mut self) {
        let actions = self.turns.clear();
        self.act(actions);
        self.cast.clear();
        self.on = self.connectors.defaults();
        self.projects.clear();
        self.character = false;
        self.era += 1;
        self.running.clear();
        self.seat(Vec::new());
        self.current = None;
        self.saved = self.written();
    }

    /// Start afresh with the seats that are in conversation `id` now, its instructions and its
    /// connectors, copied: nothing said in it comes along. A call that is running carries on.
    pub fn new_like(&mut self, id: u64) {
        let (cast, seats, brief, on, projects, character) = if self.current == Some(id) {
            let seats = self.turns.seats().to_vec();
            let brief = self.turns.brief().to_owned();
            (self.cast.clone(), seats, brief, Some(self.on.clone()), self.projects.clone(), self.character)
        } else {
            match history::load(&self.folder(), id) {
                Ok(loaded) => {
                    let mut turns = Turns::new(self.config.reply_cap, Vec::new());
                    let _ = turns.load(loaded.lines);
                    let brief = turns.brief().to_owned();
                    let seats = loaded.seats.unwrap_or_default();
                    (loaded.cast, seats, brief, loaded.connectors, loaded.projects, loaded.character)
                }
                Err(e) => return self.turns.note(&format!("{e:#}")),
            }
        };
        self.keep();
        self.leave_empty();
        self.new_conversation();
        if let Some(on) = on {
            self.on = on;
        }
        self.projects = projects;
        self.character = character;
        let find = |who: &Who| cast.iter().find(|seat| seat.who() == *who).cloned();
        self.cast = seats.iter().filter_map(find).take(self.config.max_seats).collect();
        self.seat(self.cast.iter().map(Seat::who).collect());
        self.turns.set_brief(&brief);
        self.list_now();
    }

    /// Start afresh with a scenario's characters as its seats: each a copy of the seat in the
    /// settings named in `agents`, at the same place, with the character's name and text as its
    /// instructions. The shared rules and the `modifiers` ticked become the conversation's.
    pub fn scenario(&mut self, scenario: &crate::scenario::Scenario, agents: &[String], modifiers: &[usize]) {
        let me = self.turns.me().to_owned();
        let reserved = crate::turns::reserved(&me);
        if let Some((name, _)) =
            scenario.characters.iter().find(|(name, _)| reserved.contains(&crate::turns::tag(name)))
        {
            return self.turns.note(&format!("Not imported: {name} is your own name"));
        }
        if scenario.characters.len() > self.config.max_seats {
            return self.turns.note(&format!(
                "Not imported: {} characters, and a conversation holds {} seats (see Settings)",
                scenario.characters.len(),
                self.config.max_seats
            ));
        }
        let mut cast: Vec<Seat> = Vec::new();
        let voices = self.config.voices();
        let keep = config::Auto { when: config::Recast::Clash, ..self.config.auto.clone() };
        for (i, (name, text)) in scenario.characters.iter().enumerate() {
            let agent = agents.get(i).map(String::as_str).unwrap_or_default();
            let Some(seat) = self.config.seat(Who::new(agent)).filter(|seat| self.providers.offered(seat)).cloned()
            else {
                return self.turns.note(&format!("Not imported: there is no agent {agent} for {name}"));
            };
            let here: Vec<&Seat> = cast.iter().collect();
            let roll = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), i);
            // Only the voice is picked: the character keeps its name.
            let (_, voice) = config::recast(&seat, &here, &[], &voices, &keep, roll);
            let colour = if self.config.auto.colour { config::random_colour(&here, roll) } else { seat.colour };
            cast.push(Seat { name: name.clone(), voice, colour, enabled: true, instructions: text.clone(), ..seat });
        }
        let brief: Vec<&str> = std::iter::once(scenario.shared.as_str())
            .chain(modifiers.iter().filter_map(|i| scenario.modifiers.get(*i)).map(|(_, text)| text.as_str()))
            .filter(|text| !text.trim().is_empty())
            .collect();
        self.keep();
        self.leave_empty();
        self.new_conversation();
        self.cast = cast;
        self.character = true;
        self.seat(self.cast.iter().map(Seat::who).collect());
        self.turns.set_brief(&brief.join("\n\n"));
        self.list_now();
        if let Some(id) = self.current {
            self.rename(id, &scenario.title);
        }
    }

    /// New conversation: start afresh and list it at once. One on screen that is listed with
    /// nothing said in it yet is kept instead of a second.
    pub fn new_listed(&mut self) {
        if self.current.is_some() && !history::said(&self.turns.lines) {
            return;
        }
        self.keep();
        self.leave_empty();
        self.new_conversation();
        self.list_now();
    }

    /// Put the conversation on screen, with nothing said in it, in the list.
    fn list_now(&mut self) {
        self.stamp();
        let id = history::now();
        let kept = history::Kept {
            lines: &self.turns.lines,
            seats: self.turns.seats(),
            cast: &self.cast,
            connectors: &self.on,
            projects: &self.projects,
            character: self.character,
        };
        match history::create(&self.folder(), id, kept) {
            Ok(summary) => {
                self.current = Some(id);
                self.history.insert(0, summary);
                self.saved = self.written();
            }
            Err(e) => self.turns.note(&format!("This conversation was not saved: {e:#}")),
        }
    }

    /// Remove the conversation on screen from the list if nothing was said in it and it has no
    /// name of its own, when the settings say not to keep those.
    fn leave_empty(&mut self) {
        let Some(id) = self.current else { return };
        let named = self.history.iter().any(|s| s.id == id && s.named);
        if self.config.keep_empty || named || history::said(&self.turns.lines) {
            return;
        }
        if history::delete(&self.folder(), id).is_ok() {
            self.history.retain(|s| s.id != id);
        }
    }

    /// Show a saved conversation. Any call ends: resuming it takes Start call.
    pub fn open(&mut self, id: u64) {
        self.end_call();
        self.cut();
        // A seat that came or went a moment ago is written before the conversation is left.
        self.keep();
        self.leave_empty();
        match history::load(&self.folder(), id) {
            Ok(loaded) => {
                let actions = self.turns.load(loaded.lines);
                self.act(actions);
                // Its own seats: one that has none opens with nobody in it.
                self.cast = loaded.cast;
                // A file that does not say (an imported one) has what a new conversation has.
                self.on = loaded.connectors.unwrap_or_else(|| self.connectors.defaults());
                self.projects = loaded.projects;
                self.character = loaded.character;
                self.era += 1;
                self.running.clear();
                let seats = loaded.seats.unwrap_or_default();
                self.seat(seats.into_iter().filter(|who| self.seat_of(*who).is_some()).collect());
                self.current = Some(id);
            }
            Err(e) => self.turns.note(&format!("{e:#}")),
        }
        self.stamped = self.turns.lines.len();
        self.saved = self.written();
    }

    /// Read the conversation list again, after conversations were added to the folder.
    pub fn reload_history(&mut self) {
        self.history = history::list(&self.folder());
    }

    pub fn delete(&mut self, id: u64) {
        if let Err(e) = history::delete(&self.folder(), id) {
            self.turns.note(&format!("{e:#}"));
            return;
        }
        self.history.retain(|s| s.id != id);
        if self.current == Some(id) {
            self.end_call();
            self.new_conversation();
        }
    }

    /// Move a conversation out of the main list, or back into it. It stays open if it is.
    pub fn archive(&mut self, id: u64, archived: bool) {
        if let Err(e) = history::archive(&self.folder(), id, archived) {
            self.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.archived = archived;
        }
    }

    /// Give a conversation a title. An empty one gives it back the title it had by itself.
    pub fn rename(&mut self, id: u64, title: &str) {
        match history::rename(&self.folder(), id, title) {
            Ok(summary) => {
                if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
                    *listed = summary;
                }
            }
            Err(e) => self.turns.note(&format!("{e:#}")),
        }
    }

    /// Put edited settings into effect and write them to `roundtable.toml`. False if they
    /// could not be written.
    pub fn apply(&mut self, mut new: Config) -> bool {
        new.tidy();
        new.reply_cap = new.reply_cap.clamp(1, config::MAX_REPLY_CAP);
        new.stt.languages.retain(|l| !l.is_empty());
        // The switches may have moved while the settings were open.
        (new.mic, new.sound) = (self.config.mic, self.config.sound);
        let old = std::mem::replace(&mut self.config, new);
        let was = self.turns.seats().to_vec();
        // A conversation keeps its own seats, whatever the settings now say, but a timeout may
        // have changed.
        self.reseat(&was);
        let new = &self.config;
        self.turns.cap = new.reply_cap;
        self.turns.set_me(&new.me());
        if new.stt != old.stt {
            let _ = self.listening.send(new.stt.clone());
        }
        match new.save() {
            Ok(()) => true,
            Err(e) => {
                self.turns.note(&format!("Settings are in effect but were not saved: {e:#}"));
                false
            }
        }
    }

    /// Names of the MCP servers a seat would be allowed in the conversation on screen, for
    /// showing what it is told.
    pub fn connectors_for(&self, seat: &Seat) -> Vec<String> {
        self.tables().allowed(seat)
    }

    /// The same in a new conversation.
    pub fn connectors_new(&self, seat: &Seat) -> Vec<String> {
        Tables { on: &self.connectors.defaults(), ..self.tables() }.allowed(seat)
    }

    /// Every connector, whether it is on in the conversation on screen, and who there may use it.
    pub fn connected(&self) -> Vec<Connected> {
        let tables = self.tables();
        let seats: Vec<&Seat> = self.turns.seats().iter().filter_map(|who| self.seat_of(*who)).collect();
        let open: Vec<Vec<String>> = seats.iter().map(|seat| tables.open(seat)).collect();
        let one = |name: String| {
            let uses = |(seat, open): (&&Seat, &Vec<String>)| {
                open.contains(&name).then(|| (seat.who(), !seat.without.contains(&name)))
            };
            Connected { on: self.on.contains(&name), seats: seats.iter().zip(&open).filter_map(uses).collect(), name }
        };
        self.connectors.names().into_iter().map(one).collect()
    }

    /// Turn these connectors on in the conversation on screen, and the others off. Nothing in
    /// the conversation says so: each seat is told what it may use with its next reply.
    pub fn set_connectors(&mut self, on: &[String]) {
        self.on = self.connectors.names().into_iter().filter(|name| on.contains(name)).collect();
        let was = self.turns.seats().to_vec();
        self.reseat(&was);
    }

    /// Let the seats in the conversation on screen read this folder. Nothing in the conversation
    /// says so: each seat is told what it may read with its next reply.
    pub fn add_project(&mut self, path: &std::path::Path) {
        if self.projects.iter().any(|p| p.path == path) {
            return;
        }
        self.projects.push(Project::of(path, &self.projects));
        let was = self.turns.seats().to_vec();
        self.reseat(&was);
    }

    /// Let the task at this line run, once you have read it.
    pub fn run_task(&mut self, index: usize) {
        let Some((_, crate::turns::Job::Asked, project, _)) = self.turns.task(index) else { return };
        if !self.projects.iter().any(|p| p.name.eq_ignore_ascii_case(project)) {
            let project = project.to_string();
            self.turns.set_job(index, crate::turns::Job::Dropped);
            return self.turns.note(&format!("There is no project {project} in this conversation."));
        }
        self.turns.set_job(index, crate::turns::Job::Running);
        self.start(index);
    }

    /// Do not run the task at this line, or stop it if it is running.
    pub fn drop_task(&mut self, index: usize) {
        if let Some((_, stop)) = self.running.iter().find(|(at, _)| *at == index) {
            stop.store(true, Ordering::Relaxed);
        } else {
            self.turns.set_job(index, crate::turns::Job::Dropped);
        }
    }

    /// Hand work to a project's code agent yourself: it runs at once.
    pub fn hand(&mut self, project: &str, text: &str) {
        if !self.projects.iter().any(|p| p.name == project) {
            return;
        }
        if let Some(index) = self.turns.hand(project, text) {
            self.start(index);
        }
    }

    /// Have the code agent of its project do the running task at this line.
    fn start(&mut self, index: usize) {
        let Some((by, _, name, text)) = self.turns.task(index) else { return };
        let Some(project) = self.projects.iter().find(|p| p.name.eq_ignore_ascii_case(name)).cloned() else { return };
        let by = if by == crate::turns::HUMAN { self.turns.me() } else { by.name() };
        let prompt = handoff::prompt(by, self.turns.me(), text);
        let stop = Arc::new(AtomicBool::new(false));
        self.running.push((index, stop.clone()));
        let limit = Duration::from_secs(self.config.handoff_timeout_mins.max(1) * 60);
        let (send, wake, era) = (self.send.clone(), self.wake.clone(), self.era);
        std::thread::spawn(move || {
            let result = handoff::run(&project, &prompt, limit, &stop).map_err(|e| format!("{e:#}"));
            let _ = send.send(Event::Worked { era, index, project: project.name, result });
            wake();
        });
    }

    /// Who does the work handed to a project. Its session is the other coder's, so it goes.
    pub fn set_coder(&mut self, name: &str, coder: crate::project::Coder) {
        if let Some(project) = self.projects.iter_mut().find(|p| p.name == name)
            && project.coder != coder
        {
            project.coder = coder;
            project.session = None;
            project.fork = false;
        }
    }

    /// The Claude Code sessions of a project's folder, newest first.
    pub fn sessions_of(&self, name: &str) -> Vec<crate::project::Session> {
        self.projects.iter().find(|p| p.name == name).map(|p| crate::project::sessions(&p.path)).unwrap_or_default()
    }

    /// The session work handed to a project goes on in: one of Claude Code's, or none for a new
    /// one. With `fork` the next hand-off starts a session of its own from it.
    pub fn tie(&mut self, name: &str, session: Option<String>, fork: bool) {
        if let Some(project) = self.projects.iter_mut().find(|p| p.name == name) {
            project.fork = fork && session.is_some() && project.coder == crate::project::Coder::Claude;
            project.session = session.filter(|id| !id.trim().is_empty());
        }
    }

    /// Stop the seats reading a project, by name.
    pub fn remove_project(&mut self, name: &str) {
        self.projects.retain(|p| p.name != name);
        let was = self.turns.seats().to_vec();
        self.reseat(&was);
    }

    /// The connectors in `connectors.toml`, without their headers' values.
    pub fn links(&self) -> Vec<config::Link> {
        self.connectors.links()
    }

    /// A connector being edited in the settings, as each of its tables would use it: for asking
    /// its server, unsaved, what tools it has.
    pub fn link_draft(&self, link: &config::Link) -> Vec<(String, config::Mcp)> {
        self.connectors.draft(link)
    }

    /// Write the connectors to `connectors.toml` and use them at once, also for the seats
    /// already in the conversation. A renamed one stays on where it was, a removed one goes,
    /// and a new one is on here if it is by default and nothing was said yet.
    pub fn save_connectors(&mut self, links: &[config::Link]) -> Result<(), String> {
        self.connectors = Connectors::save(&self.config.base, links).map_err(|e| format!("{e:#}"))?;
        let now = |name: &String| {
            let link = links.iter().find(|link| !link.was.is_empty() && link.was == *name)?;
            Some(link.name.trim().to_string())
        };
        self.on = self.on.iter().filter_map(now).collect();
        for seat in &mut self.cast {
            seat.without = seat.without.iter().filter_map(now).collect();
        }
        if !self.turns.said() {
            let fresh = links.iter().filter(|link| link.was.is_empty() && link.default);
            self.on.extend(fresh.map(|link| link.name.trim().to_string()));
        }
        let was = self.turns.seats().to_vec();
        self.reseat(&was);
        Ok(())
    }

    /// A new seat of each agent, then of each server in `providers.toml` not named after one.
    pub fn fresh_seats(&self) -> Vec<Seat> {
        let mut seats = Agent::ALL.map(Seat::of).to_vec();
        seats.extend(self.providers.templates());
        seats
    }

    /// Whether a seat of the settings is offered under Add a seat: it is on, and so is its server.
    /// `fresh_seats` keeps every one: the page uses them for icons, and hides the off ones itself.
    pub fn offered(&self, seat: &Seat) -> bool {
        self.providers.offered(seat)
    }

    /// The server a seat's replies would go to, key and all: for asking it which models it has.
    pub fn server_of(&self, seat: &Seat) -> Option<config::Provider> {
        self.providers.for_seat(seat)
    }

    /// A server being edited in the settings, as it would be saved: for testing it unsaved.
    pub fn server_draft(&self, server: &config::Server) -> config::Provider {
        self.providers.draft(server)
    }

    /// The servers in `providers.toml`, without their keys.
    pub fn servers(&self) -> Vec<config::Server> {
        self.providers.servers()
    }

    /// Write the servers to `providers.toml` and use them at once, also for the seats already
    /// in the conversation.
    pub fn save_servers(&mut self, servers: &[config::Server]) -> Result<(), String> {
        self.providers = Providers::save(&self.config.base, servers).map_err(|e| format!("{e:#}"))?;
        let was = self.turns.seats().to_vec();
        self.reseat(&was);
        Ok(())
    }

    /// After an import: put the settings it changed into effect, read `providers.toml` and
    /// `connectors.toml` again, and list the conversations again.
    pub fn restored(&mut self, config: Option<Config>) {
        if let Some(config) = config {
            self.apply(config);
        }
        match Providers::load(&self.config.base) {
            Ok(providers) => self.providers = providers,
            Err(e) => self.turns.note(&format!("{e:#}")),
        }
        match Connectors::load(&self.config.base) {
            Ok(connectors) => self.connectors = connectors,
            Err(e) => self.turns.note(&format!("{e:#}")),
        }
        let was = self.turns.seats().to_vec();
        self.reseat(&was);
        self.reload_history();
    }

    /// Keep the mic and sound switches in `roundtable.toml` for next time.
    fn remember_switches(&mut self) {
        self.config.mic = self.mic_on;
        self.config.sound = self.sound_on.load(Ordering::Relaxed);
        if let Err(e) = self.config.save() {
            self.turns.note(&format!("Mute switches were not saved: {e:#}"));
        }
    }

    /// Why the models stopped talking, if they did since you last spoke.
    fn ended(&self) -> Option<String> {
        if self.turns.capped() {
            Some("Reply cap reached · your turn".into())
        } else {
            self.turns.handed_back().map(|who| format!("{} handed back to you", who.name()))
        }
    }

    pub fn status(&self) -> String {
        match self.turns.phase() {
            Phase::Thinking(who) => format!("{} is thinking…", who.name()),
            Phase::Speaking(who) => format!("{} is speaking · Esc cuts them off", who.name()),
            Phase::Idle if self.turns.seats().is_empty() => "Nobody at the table · add someone above".into(),
            Phase::Idle if !self.voices_ready => "Loading voices…".into(),
            Phase::Idle if !self.live() && self.ended().is_some() => {
                format!("{} · not in a call, type below", self.ended().unwrap_or_default())
            }
            Phase::Idle if !self.live() => match self.mic {
                Mic::Loading => "Not in a call · loading speech recognition…".into(),
                Mic::Broken => "Not in a call · mic unavailable, type below".into(),
                _ => "Not in a call · replies as text, Start call to talk".into(),
            },
            Phase::Idle => {
                let turn = self.ended().unwrap_or_else(|| "Your turn".into());
                let mic = match self.mic {
                    Mic::Loading => "loading speech recognition…",
                    Mic::Broken => "mic unavailable, type below",
                    _ if !self.mic_on => "mic muted, type below",
                    Mic::Hearing => "hearing you…",
                    Mic::Transcribing => "transcribing…",
                    Mic::Waiting => "listening",
                };
                format!("{turn} · {mic}")
            }
        }
    }

    /// Whether the microphone is listening right now.
    pub fn mic_open(&self) -> bool {
        self.mic_open.load(Ordering::Relaxed)
    }

    /// The loudness eased for drawing: rises at once, falls slowly. At the microphone while
    /// it listens, at the speaker while an assistant talks. `last` is what this returned a
    /// frame ago.
    pub fn meter(&self, last: f32) -> f32 {
        let level = if self.mic_open() {
            // Full at eight times the level that counts as sound.
            let loudness = f32::from_bits(self.mic_level.load(Ordering::Relaxed));
            audio::reach(loudness, self.config.stt.threshold * 8.0)
        } else if matches!(self.turns.phase(), Phase::Speaking(_)) && self.audible() {
            audio::reach(f32::from_bits(self.out_level.load(Ordering::Relaxed)), SPEAKER_FULL)
        } else {
            return 0.0;
        };
        level.max(last * 0.85)
    }

    /// The bars that move with whoever is talking: your voice at the microphone, or the
    /// assistant that has the floor, as loud as they are. `meter` is the eased loudness from
    /// `meter`.
    pub fn activity(&self, meter: f32) -> Activity {
        let seat = |who| Tone::Seat(self.colour_of(who));
        let (tone, moving, height) = match self.turns.phase() {
            Phase::Speaking(who) if self.audible() => (seat(who), true, meter.max(0.15)),
            Phase::Speaking(who) | Phase::Thinking(who) => (seat(who), true, 0.05),
            Phase::Idle if !self.mic_open() => (if self.mic_on { Tone::Idle } else { Tone::Muted }, false, 0.0),
            Phase::Idle => match self.mic {
                Mic::Hearing => (Tone::Voice, true, meter.max(0.15)),
                Mic::Transcribing => (Tone::Voice, true, 0.05),
                _ => (Tone::Idle, false, meter * 0.5),
            },
        };
        Activity { tone, moving, height }
    }
}

/// What `Engine::saved` compares: changes whenever a line is added or cut off, somebody comes
/// or goes, a connector is turned on or off, or a project is added or removed.
fn written(turns: &Turns, cast: &[Seat], on: &[String], projects: &[Project], character: bool) -> Written {
    let last = turns.lines.last().map_or(0, |line| line.text.len());
    (turns.lines.len(), last, turns.seats().to_vec(), cast.to_vec(), on.to_vec(), projects.to_vec(), character)
}

/// The voice thread: synthesises one sentence at a time and plays it, so speech starts before
/// the whole reply is ready and can be dropped between sentences. When not `audible` (sound
/// muted, or no call) a reply counts as spoken at once.
fn speak(
    mut config: Config,
    jobs: Receiver<Voicing>,
    audible: &dyn Fn() -> bool,
    volume: Arc<AtomicU32>,
    level: Arc<AtomicU32>,
    report: impl Fn(Event),
) {
    let mut engines = tts::Engines::default();
    let load = |engines: &mut tts::Engines, config: &Config| {
        let voices = engines.voices(config);
        report(Event::Voices(voices.as_ref().err().map(|e| format!("{e:#}"))));
        voices
    };
    let mut voices = load(&mut engines, &config);
    let player = audio::Player::open(volume, level);
    for job in jobs {
        match job {
            Voicing::Reload(new) => {
                if new.kokoro != config.kokoro {
                    engines = tts::Engines::default();
                }
                config = *new;
                voices = load(&mut engines, &config);
            }
            Voicing::Chime(audio) => {
                if let Ok(player) = &player {
                    player.play(&audio);
                    while !player.idle() {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                report(Event::Chimed);
            }
            Voicing::Preview { id, seat, cancel } => {
                let text = format!("Hello {}, this is {}. This is how I sound.", config.me(), seat.name);
                let stop = || cancel.load(Ordering::Relaxed);
                let problem = match (engines.voice(&config, &seat), &player) {
                    _ if stop() => None,
                    (Ok(mut voice), Ok(player)) => play(voice.as_mut(), player, &text, &stop),
                    (Err(e), _) => Some(format!("{e:#}")),
                    (_, Err(e)) => Some(format!("no speaker ({e:#})")),
                };
                report(Event::Previewed { id, problem });
            }
            Voicing::Say { id, who, text, cancel } => {
                let stop = || cancel.load(Ordering::Relaxed) || !audible();
                let mut failure = None;
                if !stop() {
                    let voice =
                        voices.as_mut().map(|all| all.iter_mut().find(|(seat, _)| *seat == who).map(|(_, v)| v));
                    failure = match (voice, &player) {
                        (Ok(None), _) => Some("it has no voice loaded".to_string()),
                        (Ok(Some(voice)), Ok(player)) => play(voice.as_mut(), player, &text, &stop),
                        (Err(e), _) => Some(format!("no voice ({e:#})")),
                        (_, Err(e)) => Some(format!("no speaker ({e:#})")),
                    };
                }
                if cancel.load(Ordering::Relaxed) {
                    continue;
                }
                report(match failure {
                    Some(why) => Event::VoiceFailed { id, why },
                    None => Event::Spoken { id },
                });
            }
        }
    }
}

/// Speaks `text` and waits for it to finish playing, or for `stop`. Returns why it could not.
fn play(voice: &mut dyn tts::Voice, player: &audio::Player, text: &str, stop: &dyn Fn() -> bool) -> Option<String> {
    let mut failure = None;
    for sentence in tts::sentences(text) {
        if stop() {
            break;
        }
        match voice.say(&sentence) {
            Ok(audio) if !stop() => player.play(&audio),
            Ok(_) => {}
            Err(e) => {
                failure = Some(format!("voice: {e:#}"));
                break;
            }
        }
    }
    while !stop() && !player.idle() {
        std::thread::sleep(Duration::from_millis(20));
    }
    player.stop();
    failure
}
