//! The call without a window: the turn rules wired to the microphone, the models and the
//! voices. A window owns one `Engine`, calls `tick` and draws what it finds.

use crate::api;
use crate::attach::{self, Upload};
use crate::backend::{self, Answer, Backend, Cli, Prompt, Source, Uses};
use crate::command::{self, Command};
use crate::commands;
use crate::config::{self, Agent, Config, Connectors, Providers, Seat};
use crate::handoff;
use crate::history::{self, Own, Past, Summary};
use crate::memories::{self, Known};
use crate::news::{self, News};
use crate::place::{Far, Place, Site};
use crate::plugin;
use crate::plugin::images::{Artist, Drawn};
use crate::project::{Project, Reach};
use crate::prompt::{self, Block, OwnWordings, Recalled, Told};
use crate::scenario::{Origin, Scenario, Texts};
use crate::stt::{self, Heard};
use crate::summary;
use crate::turns::{self, Action, Deed, Flow, HUMAN, Phase, Speaker, Turns, Used, Who};
use crate::workspace::{Actor, Op};
use crate::{audio, tts, web};
use anyhow::Context;
use serde::Serialize;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

enum Event {
    /// From the listening thread started as number `run`: what an earlier one still says is dropped.
    Mic {
        run: u64,
        heard: Heard,
    },
    Reply {
        key: Key,
        id: u64,
        result: Result<backend::Answer, String>,
        /// The tools it used on the way.
        used: Vec<Used>,
    },
    /// What there is so far of a reply being written, when another sentence of it has ended.
    Part {
        key: Key,
        id: u64,
        text: String,
    },
    /// A reply is written, and its pictures are being drawn: nothing more of it is said before they are.
    Drawing {
        key: Key,
        id: u64,
    },
    Spoken {
        key: Key,
        id: u64,
    },
    VoiceFailed {
        key: Key,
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
    /// There is no speaker to play replies on, and why. Said once, until there was one again.
    Soundless(String),
    /// A call's chime finished playing, or could not be played.
    Chimed,
    /// A stretch of a conversation was summed up, or why not. `run` is what stops it, which
    /// `Conversation::summing` knows it by.
    Summed {
        key: Key,
        run: Arc<AtomicBool>,
        result: Result<String, String>,
    },
    /// A seat wants to open a page of a site: whether it may goes to `answer`.
    Site {
        key: Key,
        seat: String,
        site: String,
        url: String,
        answer: Sender<bool>,
    },
    /// Work handed to a code agent ended: what stops it, which `Conversation::running` knows it by.
    /// Its line may have moved meanwhile.
    Worked {
        key: Key,
        run: Arc<AtomicBool>,
        project: String,
        result: Result<handoff::Report, String>,
    },
}

/// Work for the voice thread.
enum Voicing {
    /// Say what comes through `text` until that is closed, which it is once the reply is whole:
    /// only then is it reported spoken, or the voice failed.
    Say {
        key: Key,
        id: u64,
        who: Who,
        text: Receiver<String>,
        cancel: Arc<AtomicBool>,
        /// Set when the reply failed midway.
        broken: Arc<AtomicBool>,
        /// The call it is said in: it stops once that ends or moves.
        call: u64,
        place: Place,
    },
    /// Play a sample of a voice being tried out in Settings, here and even with sound muted.
    Preview { id: u64, seat: Box<Seat>, cancel: Arc<AtomicBool> },
    /// Settings changed: load the voices again.
    Reload(Box<Config>),
    /// The chime of a call starting or ending, where the call is or was.
    Chime(tts::Audio, Place),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mic {
    Loading,
    Waiting,
    /// There is a sound, which may be a click.
    Hearing,
    /// It is you, talking.
    Talking,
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

/// The reply being given to the voice thread, a piece at a time while it is written.
struct Feed {
    id: u64,
    text: Sender<String>,
    broken: Arc<AtomicBool>,
}

/// Wakes the window when something happened that it should show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// How many tasks run by themselves after a message of yours, before the next one waits for Run: a seat is
/// told how its work went and may hand off more, with nobody there to stop it.
const MAX_ALONE: usize = 5;
const ENOUGH: &str = "Five tasks have run since your last message, so more of them wait for you to press Run.";

/// The most commands that run by themselves since the user's last message, as `MAX_ALONE`.
const MAX_COMMANDS_ALONE: usize = 10;
const ENOUGH_COMMANDS: &str =
    "Ten commands have run since your last message, so more of them wait for you to press Run.";

/// Tells the conversations open in an engine apart, whether or not they have a file yet.
pub type Key = u64;

/// One conversation as it runs: what was said, who is in it and what they may use, and the
/// work going on in it. The engine works on one at a time (`Engine::here`) and keeps the
/// others in `parked`, where their replies and tasks carry on.
pub struct Conversation {
    pub key: Key,
    pub turns: Turns,
    /// Files attached to the message being typed, sent with it.
    pub attached: Vec<Upload>,
    /// Everyone who is or was in the conversation, as they are in it: a seat is copied from the
    /// settings when it joins and is the conversation's own from then on.
    pub cast: Vec<Seat>,
    /// The seats taking part, each with its agent's CLI set up for it.
    seated: Vec<Seated>,
    /// The connectors that are on in the conversation, by name. A seat uses those of them it has
    /// a table for, unless it goes without (`Seat::without`).
    pub on: Vec<String>,
    /// The code projects the seats in the conversation may read.
    pub projects: Vec<Project>,
    /// Character mode: its seats play characters in a scene, not AI assistants in a call.
    pub character: bool,
    /// Its seats may look things up in the other conversations: a new one starts as the settings
    /// say, and is its own from then on. Not in character mode (`Engine::looks_back`).
    pub past: bool,
    /// What it has its own say on, where it does not follow the settings.
    pub own: Own,
    /// The user's own wordings of what its seats are told, where they are not as in the settings.
    pub wordings: OwnWordings,
    /// The scenario it came from, if any.
    pub origin: Option<Origin>,
    /// The tasks running in the conversation, by line, and what stops each.
    running: Vec<(usize, Arc<AtomicBool>)>,
    /// The summary being written on.
    summing: Option<Summing>,
    /// The sites its seats wait for you to allow.
    pub asks: Vec<web::Ask>,
    /// Those you allowed while it is open, and those you refused in the turns going on.
    sites: Vec<String>,
    refused: Vec<String>,
    /// Why the summary was not written, and the oldest line the seats were shown then.
    pub unsummed: Option<(String, usize)>,
    /// Set to abandon the request or speech in flight; replaced after every use.
    cancel: Arc<AtomicBool>,
    /// The reply the voice is being given, until all of it is.
    feed: Option<Feed>,
    /// The reply whose voice was let go of while its pictures are drawn, until the voice is done with
    /// what it had. What it reports then is not the end of the reply.
    paused: Option<u64>,
    /// The conversation's file, once it has been given one.
    pub current: Option<u64>,
    /// Line count and last line's length when the conversation was last written.
    saved: Written,
    /// Lines before this one are not given a time: those of a file from before lines kept one.
    stamped: usize,
}

impl Conversation {
    fn new(key: Key, config: &Config, on: Vec<String>) -> Conversation {
        let mut turns = Turns::new(config.reply_cap, Vec::new());
        turns.set_me(&config.me());
        turns.flow(config.flow());
        turns.fair = config.fair_rotation;
        // Its own from the start, so a click meant for another conversation is known too.
        turns.edition = key << 32;
        let past = config.past_conversations;
        let saved = written(&turns, &[], &on, &[], (false, past), Default::default());
        Conversation {
            key,
            turns,
            attached: Vec::new(),
            cast: Vec::new(),
            seated: Vec::new(),
            on,
            projects: Vec::new(),
            character: false,
            past,
            own: Own::default(),
            wordings: OwnWordings::new(),
            origin: None,
            running: Vec::new(),
            summing: None,
            asks: Vec::new(),
            sites: Vec::new(),
            refused: Vec::new(),
            unsummed: None,
            cancel: Arc::new(AtomicBool::new(false)),
            feed: None,
            paused: None,
            current: None,
            saved,
            stamped: 0,
        }
    }

    /// What it has its own say on, and where it came from.
    fn says(&self) -> Says {
        (self.own, self.wordings.clone(), self.origin.clone())
    }

    /// Nothing going on in it: nobody thinking or speaking, nothing waiting, no task running.
    pub fn idle(&self) -> bool {
        self.turns.phase() == Phase::Idle && self.turns.held().is_empty() && self.running.is_empty()
    }
}

/// A summary being written on: up to which line, and what stops it, set once this is let go.
struct Summing {
    to: usize,
    stop: Arc<AtomicBool>,
}

impl Drop for Summing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct Engine {
    pub config: Config,
    /// The conversation being worked on: the one a window asked about (`focus`), or the one an
    /// event is for.
    pub here: Conversation,
    /// The other conversations still open: shown in a window, or with work going on.
    parked: Vec<Conversation>,
    /// The key the next conversation gets.
    next_key: Key,
    events: Receiver<Event>,
    send: Sender<Event>,
    wake: Wake,
    /// Where each agent's replies come from, as found at startup, indexed like `Agent::ALL`.
    sources: [Result<Source, String>; Agent::ALL.len()],
    providers: Providers,
    connectors: Connectors,
    voicing: Sender<Voicing>,
    /// The thread at the microphone, with its speech model. None while Voice is off.
    listening: Option<Listening>,
    /// How many there have been: the number of the last one.
    listened: u64,
    /// The one let go last, which the next waits for.
    deaf: Option<JoinHandle<()>>,
    /// Starts one.
    ears: Ears,
    /// True during a call. The microphone is only opened while it is.
    live: Arc<AtomicBool>,
    /// The conversation in the call, the only one heard and spoken: 0 for none.
    calling: Arc<AtomicU64>,
    /// Where the call is: here outside one.
    site: Site,
    /// The mic and sound switches of this computer, while a call on a phone has its own.
    switches: Option<(bool, bool, bool)>,
    /// Within a call, the microphone thread only listens while this is true.
    mic_open: Arc<AtomicBool>,
    pub mic_on: bool,
    /// The mic was muted by muting sound, not by hand.
    mic_follows_sound: bool,
    pub mic: Mic,
    /// Off means replies appear as text only.
    sound_on: Arc<AtomicBool>,
    /// Volume of the voices in percent, read by the player as it plays, and of the app's own sounds.
    volume: Arc<AtomicU32>,
    sound_volume: Arc<AtomicU32>,
    voices_ready: bool,
    /// Off while `each` goes through the conversations, so the voices are not loaded for each.
    revoicing: bool,
    /// What the loaded voices were made from.
    voiced: Voiced,
    /// The room keeps ringing briefly after playback; the mic stays shut until then.
    quiet_until: Instant,
    /// The call on a phone was started there with talking over the seats on.
    phone_talks_over: bool,
    /// Tells the thread that listens that the talk key was let go of.
    mic_over: Arc<AtomicBool>,
    /// Whether the talk key is held down; none while there is no such key.
    held: Option<bool>,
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
    /// How far each conversation open has been told of, and what was new in the last round (`tick`).
    told: Vec<(Key, news::Told)>,
    pub news: Vec<News>,
    /// Where seats' tools leave what they want of the web, while the plugin is on; and when it was looked through.
    desk: Option<web::Desk>,
    looked: Instant,
    /// When reminders were last looked for.
    last_rung: Instant,
}

/// The loudness of a voice at which the activity bars reach the edges.
const SPEAKER_FULL: f32 = 0.2;

/// What the voices are made from: each seat in the conversation with its engine, voice and
/// speed, and where Kokoro's files are.
/// Whether Voice is on, the seats' voices, and where the models are.
type Voiced = (bool, Vec<(String, String, String, f32)>, config::Kokoro);

/// The thread that listens: it takes changed settings, and ends once this is dropped.
struct Listening {
    changes: Sender<config::Stt>,
    thread: JoinHandle<()>,
}

/// Starts a thread that listens, by the settings, as this number, after the one given has ended.
type Ears = Arc<dyn Fn(&Config, u64, Option<JoinHandle<()>>) -> Listening + Send + Sync>;

/// What a conversation has its own say on, its own wordings, and the scenario it came from.
type Says = (Own, OwnWordings, Option<Origin>);

/// Lines, the last line's text as a hash, who is in the conversation, what they are there, the
/// connectors that are on and the projects, as last written to its file.
type Written = (
    usize,
    u64,
    Vec<Who>,
    Vec<Seat>,
    Vec<String>,
    Vec<Project>,
    (bool, bool, bool, Own, OwnWordings, Option<Origin>),
    summary::Summary,
);

/// A connector as it stands in the conversation on screen.
pub struct Connected {
    pub name: String,
    pub on: bool,
    /// The seats in the conversation that have a table for it, and whether each uses it.
    pub seats: Vec<(Who, bool)>,
}

/// The settings as the voice thread reads them: its seats are the ones in the conversation, and
/// none while Voice is off.
fn voicing(config: &Config, cast: &[Seat], roster: &[Who]) -> Config {
    let seat = |who: &Who| cast.iter().find(|seat| seat.who() == *who).cloned();
    let seats = roster.iter().filter_map(seat).map(|seat| Seat { enabled: true, ..seat }).collect();
    silenced(Config { seats, ..config.clone() })
}

/// The same settings, without their seats while Voice is off.
fn silenced(mut config: Config) -> Config {
    if !plugin::is_on(&config, "voice") {
        config.seats.clear();
    }
    config
}

fn voiced(voicing: &Config) -> Voiced {
    let seat = |s: &Seat| (s.name.clone(), s.engine.clone(), s.voice.clone(), s.speed);
    let seats = voicing.seats.iter().filter(|s| s.enabled).map(seat).collect();
    (plugin::is_on(voicing, "voice"), seats, voicing.kokoro.clone())
}

/// A seat taking part: where its replies come from, or why they cannot, and what it may use.
struct Seated {
    who: Who,
    backend: Result<Arc<dyn Backend>, String>,
    open: Open,
}

/// What is open to a seat, as it is told.
#[derive(Clone)]
struct Open {
    /// The names of the MCP servers it may use.
    connectors: Vec<String>,
    /// The names of the projects it may read.
    projects: Vec<String>,
    /// Whether it may look things up in the other conversations.
    past: bool,
    /// The memories as it knows them, and whether it may search them.
    memories: Option<(Known, bool)>,
    /// Whether it has the web, and if so whether it may search.
    web: Option<bool>,
    /// Whether it may roll dice and have sums worked out.
    dice: bool,
}

/// What the seats' backends are made from.
struct Tables<'a> {
    sources: &'a [Result<Source, String>; Agent::ALL.len()],
    connectors: &'a Connectors,
    providers: &'a Providers,
    /// The connectors that are on in the conversation.
    on: &'a [String],
    projects: &'a [Project],
    /// The other conversations, where the seats may look things up in them.
    past: Option<Past>,
    /// The folder of the memories, where the conversation uses them.
    memories: Option<&'a std::path::Path>,
    /// The desk's folder, the conversation and whether there is a search, where the seats have the web.
    web: Option<(&'a std::path::Path, Key, bool)>,
    /// The desk's folder and the conversation, where the seats have dice.
    dice: Option<(&'a std::path::Path, Key)>,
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

    /// Whether a seat may look things up in the other conversations, and is told so: not at a
    /// server that takes no tools.
    fn looks_back(&self, seat: &Seat) -> bool {
        self.past.is_some() && !self.toolless(seat)
    }

    /// The memories as a seat knows them: the shared ones and its agent's own.
    fn known(&self, seat: &Seat) -> Option<Known> {
        self.memories.map(|base| Known::of(base, &seat.id))
    }

    /// A seat's way to the web: none at a server that takes no tools.
    fn asker(&self, seat: &Seat) -> Option<web::Asker> {
        let (folder, key, search) = self.web.filter(|_| !self.toolless(seat))?;
        Some(web::Asker { folder: folder.into(), key, seat: seat.who().name().into(), search })
    }

    /// A seat's way to the dice, likewise.
    fn roller(&self, seat: &Seat) -> Option<web::Asker> {
        let (folder, key) = self.dice.filter(|_| !self.toolless(seat))?;
        Some(web::Asker { folder: folder.into(), key, seat: seat.who().name().into(), search: false })
    }

    /// All of it, for what the seat is told.
    fn opened(&self, seat: &Seat) -> Open {
        Open {
            connectors: self.allowed(seat),
            projects: self.readable(seat),
            past: self.looks_back(seat),
            memories: self.known(seat).map(|known| (known, !self.toolless(seat))),
            web: self.asker(seat).map(|asker| asker.search),
            dice: self.roller(seat).is_some(),
        }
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
        let backend = tables.sources[seat.agent as usize].clone().and_then(|source| {
            let (projects, plugins) = (tables.projects.to_vec(), plugin::for_seats(config));
            let (past, memories, web) = (tables.past.clone(), tables.known(seat), tables.asker(seat));
            let dice = tables.roller(seat);
            let reach = Reach { projects, plugins, past, memories, web, dice };
            let backend = source.for_seat(seat, config.request_timeout_secs, mcp, reach, tables.providers);
            backend.map_err(|e| format!("{e:#}"))
        });
        Seated { who: seat.who(), open: tables.opened(seat), backend }
    };
    roster.iter().filter_map(|who| cast.iter().find(|seat| seat.who() == *who)).map(seat).collect()
}

/// Whether seats' tools need the app to do something: open a page or roll dice.
fn asks_the_app(config: &Config) -> bool {
    plugin::is_on(config, plugin::web::ID) || plugin::is_on(config, plugin::dice::ID)
}

/// The folder they ask in. None too if there can be none: they are then not offered those tools.
fn desk(config: &Config) -> Option<web::Desk> {
    asks_the_app(config).then(web::Desk::open)?.ok()
}

/// What the engine shares with the threads that listen and speak, and where events come in.
struct Wires {
    send: Sender<Event>,
    events: Receiver<Event>,
    live: Arc<AtomicBool>,
    calling: Arc<AtomicU64>,
    site: Site,
    mic_open: Arc<AtomicBool>,
    mic_over: Arc<AtomicBool>,
    sound_on: Arc<AtomicBool>,
    volume: Arc<AtomicU32>,
    sound_volume: Arc<AtomicU32>,
    mic_level: Arc<AtomicU32>,
    out_level: Arc<AtomicU32>,
}

impl Wires {
    fn new(config: &Config) -> Wires {
        let (send, events) = mpsc::channel();
        Wires {
            send,
            events,
            live: Arc::new(AtomicBool::new(false)),
            calling: Arc::new(AtomicU64::new(0)),
            site: Site::default(),
            mic_open: Arc::new(AtomicBool::new(false)),
            mic_over: Arc::default(),
            sound_on: Arc::new(AtomicBool::new(config.sound)),
            volume: Arc::new(AtomicU32::new(config.volume)),
            sound_volume: Arc::new(AtomicU32::new(config.sound_volume)),
            mic_level: Arc::new(AtomicU32::new(0)),
            out_level: Arc::new(AtomicU32::new(0)),
        }
    }

    /// What starts the thread that listens at the microphone.
    fn ears(&self, wake: &Wake) -> Ears {
        // A `Sender` is cloned for each thread, from under a lock: it is shared here.
        let (notify, wake) = (std::sync::Mutex::new(self.send.clone()), wake.clone());
        let (site, live) = (self.site.clone(), self.live.clone());
        let (open, over) = (self.mic_open.clone(), self.mic_over.clone());
        let ear = stt::Ear { site, live, open, over, level: self.mic_level.clone() };
        Arc::new(move |config, run, before| {
            let (changes, changed) = mpsc::channel();
            let (notify, woken) = (notify.lock().unwrap().clone(), wake.clone());
            let heard = move |heard| {
                let _ = notify.send(Event::Mic { run, heard });
                woken();
            };
            Listening { changes, thread: stt::listen(config, ear.clone(), changed, before, heard) }
        })
    }

    /// Start the thread that speaks. It takes what to say and changed settings.
    fn speak(&self, config: &Config, wake: &Wake) -> Sender<Voicing> {
        let (voicing, jobs) = mpsc::channel();
        let (notify, woken, settings) = (self.send.clone(), wake.clone(), config.clone());
        let (loudness, played) = ([self.volume.clone(), self.sound_volume.clone()], self.out_level.clone());
        let (sound, on_call, in_call) = (self.sound_on.clone(), self.live.clone(), self.calling.clone());
        let site = self.site.clone();
        // Replies are heard only in the conversation in the call, with sound on and while the call
        // stays where it is; otherwise they are text alone.
        let audible = move |key: Key, call: u64| {
            sound.load(Ordering::Relaxed)
                && on_call.load(Ordering::Relaxed)
                && in_call.load(Ordering::Relaxed) == key
                && site.number() == call
        };
        std::thread::spawn(move || {
            speak(settings, jobs, &audible, loudness, played, |event| {
                let _ = notify.send(event);
                woken();
            })
        });
        voicing
    }
}

/// A seat, the seats that know its own memories, and who is sent those.
pub type Reached = (&'static str, Vec<&'static str>, Vec<String>);

impl Engine {
    pub fn new(config: Config, wake: Wake) -> Engine {
        let wires = Wires::new(&config);
        let ears = wires.ears(&wake);
        let voicing = wires.speak(&silenced(config.clone()), &wake);
        let sources = Agent::ALL.map(|agent| Source::of(agent).map_err(|e| format!("{e:#}")));
        // Asked beside the start, so that a reply can name the model behind a CLI's default.
        for source in &sources {
            if let Ok(Source::Cli(cli)) = source {
                let (cli, wake) = (cli.clone(), wake.clone());
                std::thread::spawn(move || cli.offered(false).is_ok().then(|| wake()));
            }
        }
        Engine::wired(config, wake, wires, ears, voicing, sources)
    }

    /// The engine on threads already started, with the agents already found: it opens no device
    /// and looks for no CLI, and reads and writes only in the settings' folder (`Config::base`).
    fn wired(
        config: Config,
        wake: Wake,
        wires: Wires,
        ears: Ears,
        voicing: Sender<Voicing>,
        sources: [Result<Source, String>; Agent::ALL.len()],
    ) -> Engine {
        let mut problems = Vec::new();
        let connectors = Connectors::load(&config.base).unwrap_or_else(|e| {
            problems.push(format!("Connectors are off: {e:#}"));
            Connectors::default()
        });
        let providers = Providers::load(&config.base).unwrap_or_else(|e| {
            problems.push(format!("Providers are off: {e:#}"));
            Providers::default()
        });
        let folder = config.path("conversations".as_ref());
        history::adopt(&folder, &config.seats, &connectors.defaults());
        if !config.keep_empty {
            history::sweep(&folder);
        }
        if plugin::is_on(&config, "scenarios") {
            crate::scenario::sweep(&config.path("scenarios".as_ref()));
        }
        // A conversation starts with nobody in it: seats are added from the bar above it.
        let mut here = Conversation::new(1, &config, connectors.defaults());
        for problem in problems {
            here.turns.note(&problem);
        }
        let Wires { send, events, live, calling, site, mic_open, mic_over, sound_on, .. } = wires;
        let Wires { volume, sound_volume, mic_level, out_level, .. } = wires;
        Engine {
            history: history::list(&folder),
            told: Vec::new(),
            news: Vec::new(),
            desk: desk(&config),
            looked: Instant::now(),
            last_rung: Instant::now(),
            here,
            parked: Vec::new(),
            next_key: 2,
            previewing: None,
            previews: 0,
            chiming: 0,
            preview_cancel: Arc::new(AtomicBool::new(false)),
            live,
            calling,
            events,
            send,
            wake,
            connectors,
            sources,
            providers,
            voicing,
            listening: plugin::is_on(&config, "voice").then(|| ears(&config, 1, None)),
            listened: 1,
            deaf: None,
            ears,
            site,
            switches: None,
            mic_open,
            mic_on: config.mic,
            // Both off at start: take it that muting sound muted the mic.
            mic_follows_sound: !config.mic && !config.sound,
            mic: Mic::Loading,
            sound_on,
            volume,
            sound_volume,
            voices_ready: false,
            revoicing: true,
            voiced: voiced(&silenced(config.clone())),
            quiet_until: Instant::now(),
            phone_talks_over: false,
            mic_over,
            held: None,
            mic_level,
            out_level,
            config,
        }
    }

    /// Work on the conversation with this key: it becomes `here`, and the one that was is parked.
    /// False if no conversation open has that key.
    pub fn focus(&mut self, key: Key) -> bool {
        if self.here.key == key {
            return true;
        }
        let Some(at) = self.parked.iter().position(|c| c.key == key) else { return false };
        std::mem::swap(&mut self.here, &mut self.parked[at]);
        true
    }

    /// The open conversation with this key, wherever it is.
    pub fn conversation(&self, key: Key) -> Option<&Conversation> {
        std::iter::once(&self.here).chain(&self.parked).find(|c| c.key == key)
    }

    /// Whether the saved conversation `id` is open and has something going on in it, and whether
    /// it is in the call.
    pub fn going(&self, id: u64) -> (bool, bool) {
        let open = std::iter::once(&self.here).chain(&self.parked).find(|c| c.current == Some(id));
        open.map_or((false, false), |c| (!c.idle(), self.call_key() == Some(c.key)))
    }

    /// Open the saved conversation `id`, or with none a new one, listed at once, beside the one
    /// being worked on, which is left as it is: for a new window. One already open is taken as
    /// it is. Returns its key; the one being worked on stays `here`.
    pub fn open_aside(&mut self, id: Option<u64>) -> Key {
        let open = std::iter::once(&self.here).chain(&self.parked).find(|c| id.is_some() && c.current == id);
        if let Some(c) = open {
            return c.key;
        }
        let back = self.here.key;
        self.fresh();
        match id {
            Some(id) => self.load(id),
            None => self.list_now(),
        }
        let key = self.here.key;
        self.focus(back);
        key
    }

    /// A new conversation beside the one being worked on, in no list until it is used: for a window
    /// whose own moved to another. Returns its key.
    pub fn blank_aside(&mut self) -> Key {
        let back = self.here.key;
        self.fresh();
        let key = self.here.key;
        self.focus(back);
        key
    }

    /// A new conversation like `id` (`new_like`), beside the one being worked on, as `open_aside`.
    /// A call in either stays where it is.
    pub fn like_aside(&mut self, id: u64) -> Key {
        let back = self.here.key;
        // An empty one takes the place that `new_like` starts from; it is closed as idle.
        self.fresh();
        self.new_like(id);
        let key = self.here.key;
        self.focus(back);
        key
    }

    /// The keys of every conversation open.
    pub fn keys(&self) -> Vec<Key> {
        std::iter::once(&self.here).chain(&self.parked).map(|c| c.key).collect()
    }

    /// Do the same to every conversation open, each in turn being worked on.
    /// The voices are loaded once, for the conversation worked on before.
    fn each(&mut self, mut change: impl FnMut(&mut Self)) {
        let back = self.here.key;
        self.revoicing = false;
        for key in self.keys() {
            self.focus(key);
            change(self);
        }
        self.focus(back);
        self.revoicing = true;
        self.revoice();
    }

    /// Work on the conversation with this key, or on a new one if it is closed: a window's
    /// conversation that was deleted. Returns the key worked on.
    pub fn show(&mut self, key: Key) -> Key {
        if !self.focus(key) {
            self.fresh();
        }
        self.here.key
    }

    /// The conversation in the call, if there is a call.
    fn call_key(&self) -> Option<Key> {
        let key = self.calling.load(Ordering::Relaxed);
        (self.live() && key != 0).then_some(key)
    }

    /// Whether anything goes on in a conversation that is open: a reply, a turn, a task.
    pub fn busy(&self) -> bool {
        !self.here.idle() || self.parked.iter().any(|c| !c.idle())
    }

    /// Whether the conversation being worked on is the one in the call.
    pub fn calling(&self) -> bool {
        self.call_key() == Some(self.here.key)
    }

    /// Put a conversation aside and work on a new, empty one in its place. The one put aside
    /// carries on with what it was doing, and is closed once idle and shown nowhere (`close_idle`).
    fn fresh(&mut self) {
        let key = self.next_key;
        self.next_key += 1;
        let new = Conversation::new(key, &self.config, self.connectors.defaults());
        let old = std::mem::replace(&mut self.here, new);
        self.parked.push(old);
    }

    /// Close the conversations that are idle, out of the call and not in `shown`, once written.
    /// `here` is kept: it is what the next command works on. So is one with files attached to a message
    /// not sent yet, which are nowhere else.
    pub fn close_idle(&mut self, shown: &[Key]) {
        let call = self.call_key();
        let unsent = |c: &Conversation| c.current.is_some() && !c.attached.is_empty();
        let busy = |c: &Conversation| !c.idle() || c.summing.is_some() || unsent(c);
        let done = |c: &Conversation| !busy(c) && !shown.contains(&c.key) && Some(c.key) != call;
        let closing: Vec<Key> = self.parked.iter().filter(|c| done(c)).map(|c| c.key).collect();
        if closing.is_empty() {
            return;
        }
        let back = self.here.key;
        for key in closing {
            self.focus(key);
            self.keep();
            self.leave_empty();
            self.focus(back);
            self.parked.retain(|c| c.key != key);
        }
    }

    fn act(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Silence => {
                    self.here.cancel.store(true, Ordering::Relaxed);
                    self.here.cancel = Arc::new(AtomicBool::new(false));
                    self.here.feed = None;
                    self.hush_phone();
                }
                Action::Ask { id, who, solo } => self.ask(id, who, solo),
                // Only the conversation in the call is heard; the others' replies count as spoken.
                Action::Speak { id, .. } if !self.calling() => {
                    self.here.feed = None;
                    let _ = self.send.send(Event::Spoken { key: self.here.key, id });
                    (self.wake)();
                }
                Action::Speak { id, who, text } => {
                    self.voice(id, who, text);
                    self.here.feed = None;
                }
            }
        }
    }

    /// Stop what a phone in this conversation's call plays: the voice thread, which would, may be busy
    /// with the next sentence.
    fn hush_phone(&self) {
        if self.calling()
            && let Some(far) = self.site.far()
        {
            audio::Speaker::stop(&far);
        }
    }

    /// Give the voice thread more of this reply to say.
    fn voice(&mut self, id: u64, who: Who, text: String) {
        if self.here.feed.as_ref().is_none_or(|feed| feed.id != id) {
            let (send, said) = mpsc::channel();
            let (key, cancel, broken) = (self.here.key, self.here.cancel.clone(), Arc::new(AtomicBool::new(false)));
            let (call, place) = self.site.now();
            let job = Voicing::Say { key, id, who, text: said, cancel, broken: broken.clone(), call, place };
            let _ = self.voicing.send(job);
            self.here.feed = Some(Feed { id, text: send, broken });
        }
        if let Some(feed) = &self.here.feed {
            let _ = feed.text.send(text);
        }
    }

    /// The reply with this id came to nothing: the voice stops in what it was given of it.
    fn break_off(&mut self, id: u64) {
        if let Some(feed) = self.here.feed.take_if(|feed| feed.id == id) {
            feed.broken.store(true, Ordering::Relaxed);
            self.quiet_until = Instant::now() + Duration::from_millis(400);
        }
    }

    fn ask(&mut self, id: u64, who: Who, solo: bool) {
        if self.looks_back() && self.here.current.is_none() {
            // Its file is what the seats' look at the others leaves out: it is to have one first.
            self.keep();
        }
        let seat = self.here.seated.iter().find(|seat| seat.who == who);
        let (backend, open) = match seat.map(|seat| (&seat.backend, seat)) {
            Some((Ok(backend), seat)) => (backend.clone(), seat.open.clone()),
            Some((Err(why), _)) => {
                let _ =
                    self.send.send(Event::Reply { key: self.here.key, id, result: Err(why.clone()), used: Vec::new() });
                return;
            }
            None => {
                let (key, why) = (self.here.key, "not at the table".into());
                let _ = self.send.send(Event::Reply { key, id, result: Err(why), used: Vec::new() });
                return;
            }
        };
        let seat = self.seat_of(who).cloned().unwrap_or_default();
        let system = self.telling(&seat, who, solo, &open, prompt::system_prompt);
        // The message to answer may have come since the last tick.
        self.stamp();
        self.tell_time();
        let mut prompt = Prompt::of(&self.here.turns, who);
        let reads = self.seat_of(who).is_some_and(|seat| seat.files);
        let names = self.here.turns.files_for(who, attach::MAX_SENT, reads);
        let files = self.here.current.map(|id| attach::folder(&self.folder(), id));
        let (send, wake, cancel, key) = (self.send.clone(), self.wake.clone(), self.here.cancel.clone(), self.here.key);
        // Only a reply that is heard is worth following as it is written.
        let heard = self.audible();
        // Taken now: the seat may be given another model before the reply is in.
        let by = self.seat_of(who).map(|seat| self.played_by(seat)).unwrap_or_default();
        let artist = Artist::of(&self.config, &self.providers);
        std::thread::spawn(move || {
            let uses = Uses::default();
            // Read here, off the window's thread: images and PDFs can be large.
            prompt.files = files.map(|dir| attach::load(&dir, &names)).unwrap_or_default();
            let part = |text: &str| {
                if !cancel.load(Ordering::Relaxed) {
                    let _ = send.send(Event::Part { key, id, text: text.to_string() });
                    wake();
                }
            };
            let result = if heard {
                backend.stream(&system, &prompt, &cancel, &uses, &part)
            } else {
                backend.reply(&system, &prompt, &cancel, &uses)
            };
            // Drawn before the reply is in, so that it comes whole and the next seat is asked after it.
            let result = result.and_then(|answer| {
                let Some(artist) = &artist else { return Ok(Answer { by, ..answer }) };
                let begins = || {
                    let _ = send.send(Event::Drawing { key, id });
                    wake();
                };
                let (text, drawn) = artist.draw_all(&answer.text, &cancel, &begins);
                // With nothing else in it, why there is no picture is why there is no reply.
                let nothing = text.trim().is_empty() && drawn.pictures.is_empty() && !drawn.refused.is_empty();
                anyhow::ensure!(!nothing, "{}", drawn.refused.join("; "));
                Ok(Answer { by, text, drawn, ..answer })
            });
            let result = result.map_err(|e| format!("{e:#}"));
            if !cancel.load(Ordering::Relaxed) {
                let used = std::mem::take(&mut *uses.lock().unwrap_or_else(|e| e.into_inner()));
                let _ = send.send(Event::Reply { key, id, result, used });
                wake();
            }
        });
    }

    /// Work on the conversation an event is for. False if it is closed: what was for it is dropped.
    fn route(&mut self, event: &Event) -> bool {
        let key = match event {
            Event::Reply { key, .. }
            | Event::Part { key, .. }
            | Event::Drawing { key, .. }
            | Event::Spoken { key, .. }
            | Event::VoiceFailed { key, .. }
            | Event::Summed { key, .. }
            | Event::Site { key, .. }
            | Event::Worked { key, .. } => Some(*key),
            // What is heard, and what goes wrong with the mic or the voices, is the call's.
            Event::Mic { .. } | Event::Voices(_) | Event::Soundless(_) => self.call_key(),
            _ => None,
        };
        key.is_none_or(|key| self.focus(key))
    }

    fn handle(&mut self, event: Event) {
        if !self.route(&event) {
            return;
        }
        match event {
            Event::Reply { id, result: Ok(answer), used, .. } => {
                self.here.turns.reminding = self.reminds().then(jiff::ZonedDateTime::now);
                let on = plugin::is_on(&self.config, plugin::commands::ID);
                let projects = self.here.projects.iter().filter(|_| on);
                self.here.turns.commanding = projects.map(|p| p.name.clone()).collect();
                self.here.turns.used(id, &used);
                let (text, files, refused) = self.files_in(id, answer.text, answer.drawn);
                let before = self.here.turns.lines.len();
                let seat = self.here.turns.asked(id).and_then(|who| self.seat_of(who));
                let known = seat.and_then(|seat| self.tables().known(seat)).map(|known| known.keys());
                self.here.turns.known = known;
                let took = turns::Took { usage: answer.usage, held: answer.held };
                let actions = self.here.turns.replied_thinking(id, &text, files, &answer.thought, took);
                let start = before.min(self.here.turns.lines.len());
                for line in &mut self.here.turns.lines[start..] {
                    if matches!(line.speaker, Speaker::Model(_) | Speaker::Aside { .. }) {
                        line.by = answer.by.clone();
                    }
                }
                let said = self.here.turns.lines[start..].iter().any(|line| {
                    matches!(line.speaker, Speaker::Model(_) | Speaker::Tally)
                        || matches!(line.speaker, Speaker::Aside { to, .. } if to == HUMAN)
                });
                if said && self.config.message_sound && !self.audible() && !self.muted() {
                    self.ping();
                }
                for why in refused {
                    self.here.turns.note(&why);
                }
                // Only what was handed off just now: older work that waits is left for the user.
                let asked = |at: &usize| matches!(self.asks_to_run(*at), Some((_, turns::Job::Asked, ..)));
                let asked: Vec<usize> = (start..self.here.turns.lines.len()).filter(asked).collect();
                self.here.turns.queued.extend(asked);
                // Before the next seat is asked, which is told what runs.
                self.run_queued();
                self.act(actions);
                // Closed already when it was spoken.
                self.break_off(id);
                self.summarise();
            }
            Event::Part { id, text, .. } => {
                if self.audible()
                    && let Some((who, text)) = self.here.turns.ready(id, &text)
                {
                    self.voice(id, who, text);
                }
            }
            Event::Reply { id, result: Err(why), used, .. } => {
                self.break_off(id);
                self.here.turns.used(id, &used);
                let actions = self.here.turns.failed(id, &why);
                self.act(actions);
            }
            Event::Drawing { id, .. } => {
                if self.here.feed.take_if(|feed| feed.id == id).is_some() {
                    self.here.paused = Some(id);
                }
            }
            // A voice that failed fails again on the rest, once the reply is there to read.
            Event::Spoken { id, .. } | Event::VoiceFailed { id, .. } if self.here.paused == Some(id) => {
                self.here.paused = None;
                if self.calling() && !self.talks_over() {
                    self.quiet_until = Instant::now() + Duration::from_millis(400);
                }
                self.here.turns.pause(id);
            }
            Event::VoiceFailed { id, why, .. } => {
                let actions = self.here.turns.failed(id, &why);
                self.act(actions);
            }
            Event::Spoken { id, .. } => {
                // You may be in the middle of a word when you can talk over it.
                if self.calling() && !self.talks_over() {
                    self.quiet_until = Instant::now() + Duration::from_millis(400);
                }
                let actions = self.here.turns.spoken(id);
                self.act(actions);
            }
            Event::Previewed { id, problem } => {
                if self.previewing.as_ref().is_some_and(|(playing, _)| *playing == id) {
                    self.hush();
                }
                if let Some(why) = problem {
                    self.here.turns.note(&format!("Voice preview failed: {why}"));
                }
            }
            Event::Summed { run, result, .. } => self.summed(&run, result),
            Event::Site { seat, site, url, answer, .. } => self.wants_site(web::Ask::new(seat, site, url, answer)),
            Event::Worked { run, project, result, .. } => {
                let Some(at) = self.here.running.iter().position(|(_, stop)| Arc::ptr_eq(stop, &run)) else { return };
                let (index, _) = self.here.running.remove(at);
                let actions = match result {
                    Ok(report) => {
                        // The next hand-off goes on where this one left off.
                        if let Some(p) = self.here.projects.iter_mut().find(|p| p.name == project)
                            && report.session.is_some()
                        {
                            p.session = report.session;
                            p.spent = report.spent;
                            p.fork = false;
                        }
                        self.here.turns.worked(index, &report.text, true, report.usage)
                    }
                    Err(why) => self.here.turns.worked(index, &why, false, None),
                };
                self.run_queued();
                self.act(actions);
            }
            Event::Chimed => {
                self.chiming = self.chiming.saturating_sub(1);
                self.quiet_until = Instant::now() + Duration::from_millis(400);
            }
            Event::Voices(problem) => {
                self.voices_ready = true;
                if let Some(why) = problem {
                    self.here.turns.note(&format!("No voices, replies will be text only: {why}"));
                }
            }
            Event::Soundless(why) => {
                self.here.turns.note(&format!("No sound, replies are text only until there is a speaker: {why}"));
            }
            Event::Mic { run, .. } if self.listening.is_none() || run != self.listened => {}
            Event::Mic { heard, .. } => match heard {
                Heard::Ready | Heard::Nothing => self.mic = Mic::Waiting,
                Heard::Speaking => self.mic = Mic::Hearing,
                Heard::Sure => self.mic = Mic::Talking,
                Heard::Working => self.mic = Mic::Transcribing,
                Heard::Text(text) => {
                    self.mic = Mic::Waiting;
                    // Checked again here: the mic may have been shut while this was transcribing.
                    // What was said with the talk key held counts after it is let go of.
                    let meant = self.key_held().is_some() && self.mic_on;
                    if (meant || self.mic_open.load(Ordering::Relaxed)) && self.calling() {
                        let actions = self.here.turns.heard(&text);
                        self.act(actions);
                    }
                }
                // Of a call that is over already it does not matter.
                Heard::NoMic { call, why } if self.live() && call == self.site.number() => {
                    self.mic = Mic::Waiting;
                    self.end_call();
                    self.here.turns.note(&format!("Microphone unavailable, typing still works: {why}"));
                }
                Heard::NoMic { .. } => {}
                Heard::Failed(why) => {
                    self.mic = Mic::Broken;
                    self.mic_on = false;
                    self.end_call();
                    self.here.turns.note(&format!("Microphone unavailable, typing still works: {why}"));
                }
            },
        }
    }

    /// Take in what the microphone, the models and the voices reported since last time.
    pub fn drain(&mut self) {
        let back = self.here.key;
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
        self.focus(back);
    }

    /// Open or shut the microphone, and say how long until it may open again after speech.
    ///
    /// The mic is shut while an assistant speaks and for a moment after, so they never hear
    /// themselves, unless you can talk over them. It stays open while one is thinking so you can keep
    /// talking.
    pub fn gate(&mut self) -> Option<Duration> {
        let now = Instant::now();
        let call = self.call_key().and_then(|key| self.conversation(key));
        let speaking = call.is_some_and(|c| matches!(c.turns.phase(), Phase::Speaking(_)));
        let live = self.live.load(Ordering::Relaxed);
        let clear = (!speaking || self.talks_over())
            && self.previewing.is_none()
            && self.chiming == 0
            && now >= self.quiet_until;
        let let_go = self.key_held() == Some(false);
        let open = live && self.mic_on && clear && !let_go;
        // Said before it is shut, or the thread could throw away what it has.
        let was = self.mic_open.load(Ordering::Relaxed);
        if open || was && let_go && live && self.mic_on {
            self.mic_over.store(!open, Ordering::Relaxed);
        }
        self.mic_open.store(open, Ordering::Relaxed);
        // What was being heard is thrown away, without a word from the thread that listens.
        if !open && !let_go && matches!(self.mic, Mic::Hearing | Mic::Talking) {
            self.mic = Mic::Waiting;
        }
        (now < self.quiet_until).then(|| self.quiet_until - now)
    }

    /// Whether the mic stays open while a seat speaks in the call: as the settings say here, and as the
    /// phone said on one.
    fn talks_over(&self) -> bool {
        // Who holds the talk key means it, headphones or not.
        if self.site.far().is_some() { self.phone_talks_over } else { self.config.stt.talk_over || self.held.is_some() }
    }

    /// Whether the talk key is held, where it counts: a phone's microphone knows nothing of it.
    fn key_held(&self) -> Option<bool> {
        self.held.filter(|_| self.site.far().is_none())
    }

    /// The talk key was pressed or let go of; none is set, with none.
    pub fn talk_key(&mut self, held: Option<bool>) {
        self.held = held;
    }

    /// Cut off whoever speaks in the call, or without one in the conversation `else_in`.
    pub fn cut_call(&mut self, else_in: Option<Key>) {
        let back = self.here.key;
        if self.call_key().or(else_in).is_some_and(|key| self.focus(key)) {
            self.cut();
        }
        self.focus(back);
    }

    /// Cut off the seat you talk over, also one that began while you were talking.
    fn talk_over(&mut self) {
        let talking = self.mic == Mic::Talking || self.key_held() == Some(true) && self.mic_on;
        if !talking || !self.live() || !self.talks_over() {
            return;
        }
        let Some(key) = self.call_key() else { return };
        let speaking = |c: &Conversation| matches!(c.turns.phase(), Phase::Speaking(_));
        if self.conversation(key).is_some_and(speaking) {
            let back = self.here.key;
            self.focus(key);
            self.cut();
            self.focus(back);
        }
    }

    /// Find what is new in every conversation open, but for one that is muted or in the call. Before
    /// `close_idle`, which closes one in no window as soon as its reply is in.
    fn notice(&mut self) {
        let call = self.call_key();
        let mut told = std::mem::take(&mut self.told);
        self.news.clear();
        let open = || std::iter::once(&self.here).chain(&self.parked);
        told.retain(|(key, _)| open().any(|c| c.key == *key));
        for c in open() {
            let (lines, edition) = (&c.turns.lines, c.turns.edition);
            let Some((_, told)) = told.iter_mut().find(|(key, _)| *key == c.key) else {
                told.push((c.key, news::Told::all(lines, &c.turns.queued, edition)));
                continue;
            };
            let free = c.turns.phase() == Phase::Idle && c.turns.held().is_empty();
            let Some(what) = told.news(lines, &c.turns.queued, edition, free) else { continue };
            let saved = self.history.iter().find(|s| Some(s.id) == c.current);
            if Some(c.key) != call && !saved.is_some_and(|s| s.muted) {
                let title = saved.map(|s| s.title.clone()).unwrap_or_default();
                self.news.push(News { key: c.key, id: c.current, title, what });
            }
        }
        self.told = told;
    }

    /// One round: `drain`, `keep` every conversation open, close those idle and not in `shown`,
    /// and `gate`.
    pub fn tick(&mut self, shown: &[Key]) -> Option<Duration> {
        self.drain();
        self.surf();
        self.ring();
        self.talk_over();
        let back = self.here.key;
        for key in self.keys() {
            self.focus(key);
            self.keep();
        }
        self.focus(back);
        self.notice();
        self.close_idle(shown);
        // A phone that is not back in time takes its call with it.
        if self.site.far().is_some_and(|far| far.gone()) {
            self.end_call();
        }
        self.gate()
    }

    /// You typed something, for the seats in `to` alone or, with none, for everyone: a message,
    /// or a command (`command.rs`). A message to everyone is always answered; without `answer`,
    /// what a command puts in the conversation is only there to be read. One that cannot be
    /// carried out is refused, and what was attached stays so.
    pub fn command(&mut self, to: &[String], typed: &str, answer: bool) -> anyhow::Result<()> {
        let command =
            command::parse(typed, self.here.turns.seats(), &self.here.turns.groups()).map_err(anyhow::Error::msg)?;
        let (deed, text) = match command {
            Command::Say(text) if to.is_empty() => {
                self.say(&text);
                return Ok(());
            }
            Command::Say(text) => (Deed::Said, text),
            Command::Do(deed, text) => (deed, text),
            Command::Roll(dice, what) => {
                let random = || std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0u8);
                (Deed::Happened, dice.roll(self.here.turns.me(), &what, random))
            }
            Command::Remind(text) => {
                anyhow::ensure!(
                    plugin::is_on(&self.config, plugin::reminders::ID),
                    "Turn on Reminders under Settings, Plugins"
                );
                anyhow::ensure!(self.reminds(), "There are no reminders in character mode");
                anyhow::ensure!(to.is_empty(), "A reminder is for everyone: pick Everyone in the To menu");
                let found =
                    crate::reminders::split(&text, &jiff::ZonedDateTime::now()).filter(|(_, what)| !what.is_empty());
                let (due, what) =
                    found.context("Write when and of what: /remind 20m check the oven, or 18:30 dinner")?;
                self.here.turns.set_reminder(crate::turns::HUMAN, due, false, what);
                return Ok(());
            }
            Command::Vote(text) => {
                anyhow::ensure!(to.is_empty(), "A vote is for everyone: pick Everyone in the To menu");
                let actions = self.here.turns.vote(&text).map_err(anyhow::Error::msg)?;
                self.act(actions);
                return Ok(());
            }
            Command::To(them, text) => {
                let names: Vec<String> = them.iter().map(|who| who.name().to_string()).collect();
                self.tell(&names, Deed::Said, &text, answer);
                return Ok(());
            }
            Command::Next(who) => {
                if self.here.turns.phase() != Phase::Idle {
                    anyhow::bail!("Someone is already speaking");
                }
                let actions = self.here.turns.go_on(who);
                self.act(actions);
                return Ok(());
            }
        };
        if !to.is_empty() {
            self.tell(to, deed, &text, answer);
        } else if let Some(names) = self.keep_files() {
            if answer {
                let actions = self.here.turns.typed_as(deed, &text, names);
                self.act(actions);
            } else {
                self.here.turns.put_down(deed, &text, names);
            }
        }
        Ok(())
    }

    /// You said something to everyone, with the files attached to it.
    pub fn say(&mut self, text: &str) {
        let Some(names) = self.keep_files() else { return };
        let actions = self.here.turns.typed_with(text, names);
        self.act(actions);
    }

    /// You wrote to some seats alone, with the files attached: each gets its own copy and the
    /// files, and none is told of the others. With `answer` each is asked to answer, privately.
    pub fn tell(&mut self, to: &[String], deed: Deed, text: &str, answer: bool) {
        let Some(names) = self.keep_files() else { return };
        let mut actions = Vec::new();
        let mut done = Vec::new();
        for name in to {
            let who = Who::new(name);
            if done.contains(&who) {
                continue;
            }
            done.push(who);
            actions.extend(self.here.turns.tell_as(who, deed, text, answer, names.clone()));
        }
        self.act(actions);
    }

    /// Take a waiting message back to be typed again: returns its text, and its files are
    /// attached again (and no longer kept, since no line names them).
    pub fn recall(&mut self, index: usize) -> Option<String> {
        let (text, names) = self.here.turns.unhold(index)?;
        self.reattach(&names);
        Some(text)
    }

    /// Attach files kept with the conversation to the message being typed again: no line names them now.
    fn reattach(&mut self, names: &[String]) {
        let Some(id) = self.here.current.filter(|_| !names.is_empty()) else { return };
        let dir = attach::folder(&self.folder(), id);
        for file in attach::load(&dir, names) {
            let _ = std::fs::remove_file(dir.join(&file.name));
            if self.here.attached.len() < attach::MAX_FILES {
                self.here.attached.push(Upload { name: file.name, kind: file.kind, bytes: file.bytes });
            }
        }
    }

    /// Refuse what was asked about a line of a conversation that has changed since, by the
    /// `Turns::edition` it was asked for: another line may be in its place.
    pub fn unchanged(&self, edition: u64) -> anyhow::Result<()> {
        anyhow::ensure!(edition == self.here.turns.edition, "The conversation changed meanwhile: try again");
        Ok(())
    }

    /// Change the text of a message of yours. The seats see it from their next reply on.
    pub fn amend(&mut self, index: usize, text: &str) -> anyhow::Result<()> {
        self.here.turns.amend(index, text).map_err(anyhow::Error::msg)?;
        self.sum_again(index);
        Ok(())
    }

    /// Put an emoji on a message, or take yours off it. The seats see it from their next reply on.
    pub fn react(&mut self, index: usize, emoji: &str) -> anyhow::Result<()> {
        self.here.turns.react(index, emoji).map_err(anyhow::Error::msg)
    }

    /// Delete a message or a reply, with `rest` all that came after it too, and their files.
    pub fn delete_line(&mut self, index: usize, rest: bool) -> anyhow::Result<()> {
        let files = self.remove(index, rest)?;
        self.forget_files(&files);
        Ok(())
    }

    /// Take the message just sent back to be typed again, stopping its answer: its text and who it was
    /// for alone. Its files are attached again.
    pub fn take_back(&mut self, index: usize) -> anyhow::Result<(String, Vec<String>)> {
        let turns = &self.here.turns;
        anyhow::ensure!(turns.fresh(index), "It was answered meanwhile: edit it again");
        let sent = turns.sent(index).context("only your own messages can be edited")?;
        turns.resendable(index, &sent.text).map_err(anyhow::Error::msg)?;
        let room = attach::MAX_FILES.saturating_sub(self.here.attached.len());
        anyhow::ensure!(sent.files.len() <= room, "Take the files off the message you are writing first");
        self.remove(index, false)?;
        self.reattach(&sent.files);
        Ok((sent.typed(), sent.to.iter().map(|who| who.name().to_string()).collect()))
    }

    /// Send a message of yours again with another text, in place of it and all that came after.
    pub fn ask_again(&mut self, index: usize, text: &str) -> anyhow::Result<()> {
        let sent = self.here.turns.resendable(index, text).map_err(anyhow::Error::msg)?;
        let files = self.remove(index, true)?;
        let turns = &mut self.here.turns;
        let actions = if sent.deed == Deed::Vote {
            turns.vote(&sent.text).map_err(anyhow::Error::msg)?
        } else if sent.to.is_empty() {
            turns.typed_as(sent.deed, &sent.text, sent.files)
        } else {
            let tell = |who: &Who| turns.tell_as(*who, sent.deed, &sent.text, true, sent.files.clone());
            sent.to.iter().flat_map(tell).collect()
        };
        self.act(actions);
        self.forget_files(&files);
        Ok(())
    }

    /// Take lines away (`Turns::remove`) and have everything that knows lines by their place follow.
    /// Returns the files they had, which are still kept.
    fn remove(&mut self, index: usize, rest: bool) -> anyhow::Result<Vec<String>> {
        self.stamp();
        let gone = self.here.turns.remove(index, rest).map_err(anyhow::Error::msg)?;
        for (line, _) in &mut self.here.running {
            *line -= gone.lines.partition_point(|at| at < line);
        }
        self.here.stamped = self.here.turns.lines.len();
        self.sum_again(gone.lines.first().copied().unwrap_or(index));
        self.act(gone.actions);
        Ok(gone.files)
    }

    /// Delete files of lines that were taken away, once the conversation is saved without them. One
    /// that another message has stays.
    fn forget_files(&mut self, names: &[String]) {
        self.keep();
        let Some(id) = self.here.current else { return };
        let dir = attach::folder(&self.folder(), id);
        for name in names.iter().filter(|name| !self.here.turns.has_file(name)) {
            let _ = std::fs::remove_file(dir.join(attach::clean_name(name)));
        }
    }

    /// Attach a file to the message being typed. Refused past `attach::MAX_FILES`.
    pub fn attach(&mut self, upload: Upload) -> Result<(), String> {
        if self.here.attached.len() >= attach::MAX_FILES {
            return Err(format!("A message takes {} files at most", attach::MAX_FILES));
        }
        self.here.attached.push(upload);
        Ok(())
    }

    /// Take a file off the message being typed.
    pub fn unattach(&mut self, index: usize) {
        if index < self.here.attached.len() {
            self.here.attached.remove(index);
        }
    }

    /// Keep the attached files with the conversation, which gets its id now if it had none.
    /// None if that failed: the files stay attached, and the note says why.
    fn keep_files(&mut self) -> Option<Vec<String>> {
        if self.here.attached.is_empty() {
            return Some(Vec::new());
        }
        let id = self.here.current.unwrap_or_else(|| self.new_id());
        self.here.current = Some(id);
        match attach::store(&attach::folder(&self.folder(), id), &self.here.attached) {
            Ok(names) => {
                self.here.attached.clear();
                Some(names)
            }
            Err(e) => {
                self.here.turns.note(&format!("The files were not attached: {e:#}"));
                None
            }
        }
    }

    /// The files a reply hands over, from a seat that may: taken out of its text and kept with
    /// the conversation, as the pictures drawn for it are. Returns the rest of the text, the kept names, and notes on any left out.
    fn files_in(&mut self, id: u64, text: String, drawn: Drawn) -> (String, Vec<String>, Vec<String>) {
        let Some(who) = self.here.turns.asked(id) else { return (text, Vec::new(), Vec::new()) };
        let (rest, mut files, mut refused) = match self.seat_of(who) {
            Some(seat) if seat.files => attach::take_files(&text),
            _ => (text, Vec::new(), Vec::new()),
        };
        refused.extend(drawn.refused);
        for (name, bytes) in drawn.pictures {
            match attach::upload(&name, bytes) {
                Ok(picture) => files.push(picture),
                Err(why) => refused.push(format!("{why:#}")),
            }
        }
        if files.is_empty() {
            return (rest, Vec::new(), refused);
        }
        let id = self.here.current.unwrap_or_else(|| self.new_id());
        self.here.current = Some(id);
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
        let path = attach::folder(&self.folder(), self.here.current?).join(attach::clean_name(name));
        path.is_file().then_some(path)
    }

    /// Send a waiting message now, cutting off whoever has the floor.
    pub fn send_now(&mut self, index: usize) {
        let actions = self.here.turns.send_now(index);
        self.act(actions);
    }

    /// Try a failed turn again, by its line, once the floor is free.
    pub fn retry(&mut self, index: usize) {
        let actions = self.here.turns.retry(index);
        self.act(actions);
    }

    /// Stop whoever is thinking or speaking.
    pub fn cut(&mut self) {
        let actions = self.here.turns.cut();
        self.act(actions);
    }

    pub fn live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }

    /// Start a call in the conversation being worked on, with the rising chime before the mic
    /// opens; a call in another conversation, or on a phone, ends first. Refused with nobody at the
    /// table, no microphone or Voice off.
    pub fn start_call(&mut self) {
        self.call_from(Place::Here);
    }

    /// `start_call` on a phone, whose microphone and speaker it goes through. The call has mic and
    /// sound switches of its own: they start on, and are not kept. With `talk_over` you can talk over
    /// the seats, whatever the settings say of this computer.
    pub fn start_call_on(&mut self, phone: Far, talk_over: bool) {
        self.call_from(Place::Far(phone));
        self.phone_talks_over = talk_over;
    }

    fn call_from(&mut self, place: Place) {
        let there = self.site.far().map(|far| far.phone())
            == match &place {
                Place::Here => None,
                Place::Far(far) => Some(far.phone()),
            };
        if self.calling() && there || self.here.turns.seats().is_empty() || self.mic == Mic::Broken || !self.voiced_on()
        {
            return;
        }
        self.end_call();
        if let Place::Far(_) = place {
            self.switches = Some((self.mic_on, self.sound(), self.mic_follows_sound));
            (self.mic_on, self.mic_follows_sound) = (true, false);
            self.sound_on.store(true, Ordering::Relaxed);
        }
        self.site.go(place);
        self.calling.store(self.here.key, Ordering::Relaxed);
        self.revoice();
        self.chime(true);
        self.live.store(true, Ordering::Relaxed);
    }

    /// Whether there are calls and voices at all: the Voice plugin.
    fn voiced_on(&self) -> bool {
        plugin::is_on(&self.config, "voice")
    }

    /// Start or let go of the thread that listens, as Voice was turned on or off. Off, the call
    /// ends first; the speech model goes with the thread, and the voices with `revoice`.
    fn listen(&mut self) {
        if self.voiced_on() == self.listening.is_some() {
            return;
        }
        self.mic = Mic::Loading;
        if let Some(Listening { changes, thread }) = self.listening.take() {
            self.end_call();
            self.hush();
            drop(changes);
            self.deaf = Some(thread);
        } else {
            self.listened += 1;
            self.listening = Some((self.ears)(&self.config, self.listened, self.deaf.take()));
        }
    }

    /// Close the mic and the sound, then play the falling chime. A reply in progress carries
    /// on, as text.
    pub fn end_call(&mut self) {
        if !self.live.swap(false, Ordering::Relaxed) {
            return;
        }
        if let Some(far) = self.site.far() {
            audio::Speaker::stop(&far);
        }
        self.mic_open.store(false, Ordering::Relaxed);
        self.chime(false);
        self.site.go(Place::Here);
        if let Some((mic, sound, follows)) = self.switches.take() {
            (self.mic_on, self.mic_follows_sound) = (mic && self.mic != Mic::Broken, follows);
            self.sound_on.store(sound, Ordering::Relaxed);
        }
    }

    /// Whether the call is on this phone.
    pub fn call_on(&self, phone: u64) -> bool {
        self.live() && self.site.far().is_some_and(|far| far.phone() == phone)
    }

    /// The phone's name, if the conversation being worked on is in a call on one.
    pub fn call_place(&self) -> Option<String> {
        self.site.far().filter(|_| self.calling()).map(|far| far.name().to_string())
    }

    /// End the call if it is on this phone and in another conversation than `stays`, the one the
    /// phone shows next.
    pub fn hang_up(&mut self, phone: u64, stays: Option<Key>) {
        if self.call_on(phone) && self.call_key() != stays {
            self.end_call();
        }
    }

    /// Where the call is, for what moves the sound of phones.
    pub fn site(&self) -> Site {
        self.site.clone()
    }

    /// End the call if it is in the conversation being worked on.
    fn end_call_here(&mut self) {
        if self.calling() {
            self.end_call();
        }
    }

    /// Play a call's chime where the call is, unless sound is muted.
    fn chime(&mut self, rising: bool) {
        self.sound_out(audio::chime(rising));
    }

    fn sound_out(&mut self, sound: tts::Audio) {
        if self.sound() && self.voicing.send(Voicing::Chime(sound, self.site.now().1)).is_ok() {
            self.chiming += 1;
        }
    }

    /// Play the sound of a message that is not spoken, unless sound is muted. In the call it
    /// shuts the mic while it plays, as a chime does.
    fn ping(&mut self) {
        self.sound_out(audio::ping());
    }

    /// The conversation being worked on is muted: its messages come without a sound.
    fn muted(&self) -> bool {
        self.history.iter().any(|s| Some(s.id) == self.here.current && s.muted)
    }

    pub fn sound(&self) -> bool {
        self.sound_on.load(Ordering::Relaxed)
    }

    /// Replies in the conversation being worked on are heard: it is in the call, with sound on.
    /// Outside the call they are text only.
    pub fn audible(&self) -> bool {
        self.calling() && self.sound()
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

    /// Volume of the voices and of the app's own sounds in percent, heard at once and not saved.
    pub fn set_volumes(&self, voices: u32, sounds: u32) {
        self.volume.store(voices.min(100), Ordering::Relaxed);
        self.sound_volume.store(sounds.min(100), Ordering::Relaxed);
    }

    /// `set_volumes`, saved.
    pub fn keep_volumes(&mut self, voices: u32, sounds: u32) {
        self.set_volumes(voices, sounds);
        (self.config.volume, self.config.sound_volume) = (voices.min(100), sounds.min(100));
        if let Err(e) = self.config.save() {
            self.here.turns.note(&format!("The volume was not saved: {e:#}"));
        }
    }

    /// Both volumes as saved. None while a call is on a phone, which has a volume of its own.
    pub fn volumes(&self) -> Option<(u32, u32)> {
        self.site.far().is_none().then_some((self.config.volume, self.config.sound_volume))
    }

    /// Play a sample of a voice as set up in the settings window, in place of any other
    /// preview. `key` is what the page calls the seat.
    pub fn preview(&mut self, key: String, seat: Seat) {
        self.hush();
        if !self.voiced_on() {
            return;
        }
        self.previews += 1;
        self.previewing = Some((self.previews, key));
        let job = Voicing::Preview { id: self.previews, seat: Box::new(seat), cancel: self.preview_cancel.clone() };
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
        let lines = &mut self.here.turns.lines;
        let from = self.here.stamped.min(lines.len());
        let mut now = None;
        for line in lines[from..].iter_mut().filter(|line| line.at.is_none()) {
            line.at = Some(*now.get_or_insert_with(history::now));
        }
        self.here.stamped = lines.len();
    }

    /// Give `turns` the time for the prompts written next, or none where the seats are not told it. Characters
    /// are not: their story has a time of its own.
    fn tell_time(&mut self) {
        let told = self.config.tell_time && !self.here.character;
        self.here.turns.now = told.then(history::clock);
        self.here.turns.reminding = self.reminds().then(jiff::ZonedDateTime::now);
    }

    /// The id of a new conversation: when it was made, or the first after that no other has, whose file it
    /// would take over.
    fn new_id(&self) -> u64 {
        let open = std::iter::once(&self.here).chain(&self.parked).filter_map(|c| c.current);
        let taken: HashSet<u64> = open.chain(self.history.iter().map(|kept| kept.id)).collect();
        (history::now()..).find(|id| !taken.contains(id)).unwrap_or_else(history::now)
    }

    /// Write the conversation to its file if it changed since it was last written.
    pub fn keep(&mut self) {
        self.stamp();
        let now = self.written();
        if now == self.here.saved {
            return;
        }
        self.here.saved = now;
        let id = self.here.current.unwrap_or_else(|| self.new_id());
        let listed = self.history.iter().find(|s| s.id == id);
        let (archived, withheld) = listed.map_or((false, false), |s| (s.archived, s.withheld));
        let (muted, pinned) = listed.map_or((false, false), |s| (s.muted, s.pinned));
        let name = listed.filter(|s| s.named).map(|s| s.title.clone());
        let (folder, tags) = listed.map(|s| (s.folder.clone(), s.tags.clone())).unwrap_or_default();
        let (folder, tags) = (folder.as_deref(), &tags[..]);
        let marks = history::Marks { archived, withheld, muted, pinned, folder, tags, name: name.as_deref() };
        let kept = history::Kept {
            lines: &self.here.turns.lines,
            seats: self.here.turns.seats(),
            cast: &self.here.cast,
            connectors: &self.here.on,
            projects: &self.here.projects,
            character: self.here.character,
            actions: self.here.turns.actions,
            past: self.here.past,
            own: self.here.own,
            wordings: &self.here.wordings,
            origin: self.here.origin.as_ref(),
            summary: &self.here.turns.summary,
            board: &self.here.turns.board,
        };
        match history::save(&self.folder(), id, kept, marks) {
            Ok(Some(summary)) => {
                self.filed(id);
                match self.history.iter_mut().find(|s| s.id == id) {
                    Some(listed) => *listed = summary,
                    None => self.history.insert(0, summary),
                }
            }
            Ok(None) => {}
            Err(e) => {
                self.here.turns.note(&format!("This conversation was not saved: {e:#}"));
                self.here.saved = self.written();
            }
        }
    }

    fn tables(&self) -> Tables<'_> {
        let (sources, connectors, providers) = (&self.sources, &self.connectors, &self.providers);
        let past = || Past { folder: self.folder(), current: self.here.current, me: self.config.me() };
        let past = self.looks_back().then(past);
        let memories = self.remembers().then_some(self.config.base.as_path());
        let (on, projects) = (&self.here.on[..], &self.here.projects[..]);
        let desk = self.desk.as_ref().filter(|_| self.surfs());
        let web = desk.map(|desk| (desk.folder.as_path(), self.here.key, self.config.web.searches()));
        let desk = self.desk.as_ref().filter(|_| plugin::is_on(&self.config, plugin::dice::ID));
        let dice = desk.map(|desk| (desk.folder.as_path(), self.here.key));
        Tables { sources, connectors, providers, on, projects, past, memories, web, dice }
    }

    /// Whether reminders can be set in the conversation, and go off. Not in a story, which has a time of its own.
    fn reminds(&self) -> bool {
        plugin::is_on(&self.config, plugin::reminders::ID) && !self.here.character
    }

    /// Let the reminders that are due go off, in the conversations that are closed too: those are opened aside.
    fn ring(&mut self) {
        const EVERY: Duration = Duration::from_millis(500);
        if self.last_rung.elapsed() < EVERY || !plugin::is_on(&self.config, plugin::reminders::ID) {
            return;
        }
        self.last_rung = Instant::now();
        let (now, back) = (history::now(), self.here.key);
        let ripe = |s: &&history::Summary| s.due.is_some_and(|due| due <= now);
        let closed: Vec<u64> = self.history.iter().filter(ripe).map(|s| s.id).collect();
        for id in closed {
            self.open_aside(Some(id));
            // Written again once it went off. One whose file cannot be read is not opened over and over.
            if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
                listed.due = None;
            }
        }
        for key in self.keys() {
            self.focus(key);
            while let Some(index) = self.here.turns.due(now).filter(|_| self.reminds()) {
                let actions = self.here.turns.ring(index);
                self.stamp();
                if !self.audible() && self.config.message_sound && !self.muted() {
                    self.ping();
                }
                self.act(actions);
            }
        }
        self.focus(back);
    }

    /// Cancel the reminder at this line.
    pub fn drop_reminder(&mut self, index: usize) -> anyhow::Result<()> {
        self.here.turns.drop_reminder(index).map_err(anyhow::Error::msg)
    }

    /// Whether the seats in the conversation have the web, those of them that take tools.
    fn surfs(&self) -> bool {
        plugin::is_on(&self.config, plugin::web::ID) && self.here.own.web != Some(false)
    }

    /// Take up what seats' tools want of the web, each on a thread of its own, and say no to those who wait for
    /// a site in vain: their turn was ended, or nobody answered.
    fn surf(&mut self) {
        const EVERY: Duration = Duration::from_millis(100);
        let back = self.here.key;
        let mut left = Vec::new();
        if let Some(desk) = self.desk.as_ref().filter(|_| self.looked.elapsed() >= EVERY) {
            left = desk.taken();
            self.looked = Instant::now();
        }
        for (asked, reply) in left {
            if asked.tool == plugin::dice::ROLL {
                let here = self.focus(asked.key);
                reply.send(if here { self.roll(&asked) } else { Err(anyhow::anyhow!("the conversation is closed")) });
                continue;
            }
            if !self.focus(asked.key) || !self.surfs() || !self.thinks(&asked.seat) {
                reply.send(Err(anyhow::anyhow!("the web is not open to you now")));
                continue;
            }
            let (settings, me) = (self.config.web.clone(), self.here.turns.me().to_string());
            let (send, wake) = (self.send.clone(), self.wake.clone());
            std::thread::spawn(move || {
                let began = Instant::now();
                let mut allow = |site: &str, url: &str| {
                    let (answer, said) = mpsc::channel();
                    let (key, seat) = (asked.key, asked.seat.clone());
                    let _ = send.send(Event::Site { key, seat, site: site.into(), url: url.into(), answer });
                    wake();
                    // What is left has to do for the page too.
                    let left = web::WAIT.saturating_sub(began.elapsed());
                    match said.recv_timeout(left) {
                        Ok(true) => Ok(()),
                        Ok(false) => anyhow::bail!("{me} does not allow {site}: do not ask for it again now"),
                        Err(_) => anyhow::bail!("{me} has not said whether {site} may be opened: go on without it"),
                    }
                };
                reply.send(web::run(&settings, &asked.tool, &asked.arguments, &mut allow));
            });
        }
        for key in self.keys() {
            self.focus(key);
            self.settle_sites();
        }
        self.focus(back);
    }

    /// Roll the dice a seat asked for, and put it down for everyone. What it is told is what they see.
    fn roll(&mut self, asked: &web::Asked) -> anyhow::Result<String> {
        const MAX_FOR: usize = 100;
        let text = |key: &str| asked.arguments[key].as_str().unwrap_or("").trim().to_string();
        let on = plugin::is_on(&self.config, plugin::dice::ID) && self.thinks(&asked.seat);
        anyhow::ensure!(on, "you cannot roll now");
        let dice = command::Dice::parse(&text("dice").replace(' ', ""));
        let dice = dice.context("write the dice as 2d6, d20 or 3d8+2: up to 100 dice of 2 to 1000 sides")?;
        let what: String = text("for").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_FOR).collect();
        let what = what.strip_prefix("for ").unwrap_or(&what);
        let what = if what.is_empty() { String::new() } else { format!("for {what}") };
        let random = || std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0u8);
        let said = dice.roll("", &what, random).trim_start().to_string();
        anyhow::ensure!(self.here.turns.rolled(Who::new(&asked.seat), &said), "you have rolled enough for one reply");
        Ok(format!("{} {said}", asked.seat))
    }

    /// Whether a seat of this name is working on a reply in the conversation being worked on.
    fn thinks(&self, seat: &str) -> bool {
        self.here.turns.phase() == Phase::Thinking(Who::new(seat))
    }

    /// Whether a site may be opened, where that is known. It is asked again at each site and each page, so what
    /// is changed in the settings counts at once.
    fn may_open(&self, site: &str) -> Option<bool> {
        let web = &self.config.web;
        match () {
            () if !self.surfs() || self.here.refused.iter().any(|no| no == site) => Some(false),
            () if !web.ask || web::listed(&web.sites, site) || web::listed(&self.here.sites, site) => Some(true),
            () => None,
        }
    }

    /// A seat wants to open a page: answer it, or ask you.
    fn wants_site(&mut self, ask: web::Ask) {
        self.here.asks.push(ask);
        self.settle_sites();
    }

    /// Answer who can be answered, and let go of those whose turn or time is over.
    fn settle_sites(&mut self) {
        if self.here.turns.phase() == Phase::Idle {
            self.here.refused.clear();
        }
        let asks = std::mem::take(&mut self.here.asks);
        for ask in asks {
            match self.may_open(&ask.site) {
                _ if !self.thinks(&ask.seat) || ask.since.elapsed() > web::WAIT => {}
                Some(may) => drop(ask.answer.send(may)),
                None => self.here.asks.push(ask),
            }
        }
    }

    /// Say whether a site may be opened, by the number of what asks. Does nothing if that waits no more.
    pub fn answer_site(&mut self, id: u64, choice: web::Choice) {
        let Some(site) = self.here.asks.iter().find(|ask| ask.id == id).map(|ask| ask.site.clone()) else { return };
        match choice {
            web::Choice::No => self.here.refused.push(site),
            web::Choice::Now => self.here.sites.push(site),
            web::Choice::Always => {
                self.config.web.sites.push(site);
                if let Err(e) = self.config.save() {
                    self.here.turns.note(&format!("The site is allowed but that was not saved: {e:#}"));
                }
            }
        }
        self.settle_sites();
    }

    /// Give the seats in the conversation on screen the web or not, from the next reply on; what one is at is
    /// refused at once. It leaves no line.
    pub fn set_web(&mut self, on: bool) {
        self.here.own.web = (!on).then_some(false);
        self.set_up();
        self.settle_sites();
    }

    /// Whether the seats in the conversation know and propose memories. Characters do not: what is
    /// real stays out of their story, and their story out of the memories.
    pub fn remembers(&self) -> bool {
        plugin::is_on(&self.config, plugin::memories::ID)
            && !self.here.character
            && self.here.own.memories != Some(false)
    }

    /// Where a memory for everyone goes: whoever answers for the agents that may be added and for the
    /// seats here. And each seat of the cast, since one that left may still have proposed one, with
    /// those that know its agent's own memories (it and others of that agent, or nobody if it can
    /// have none) and where they go.
    pub fn reached(&self) -> (Vec<String>, Vec<Reached>) {
        let here: Vec<&Seat> = self.here.turns.seats().iter().filter_map(|who| self.seat_of(*who)).collect();
        let offered = self.config.seats.iter().filter(|seat| self.offered(seat));
        let everyone = self.providers.reached(offered.chain(here.iter().copied()));
        let cast = &self.here.cast;
        let seats = cast.iter().map(|seat| {
            let same: Vec<&Seat> = cast.iter().filter(|other| !seat.id.is_empty() && other.id == seat.id).collect();
            let names = same.iter().map(|other| other.who().name()).collect();
            (seat.who().name(), names, self.providers.reached(same.into_iter()))
        });
        (everyone, seats.collect())
    }

    /// The id of an agent in the settings, given to it now if it had none.
    pub fn agent_id(&mut self, name: &str) -> Option<String> {
        let who = Who::new(name);
        let seat = self.config.seats.iter_mut().find(|seat| seat.who() == who)?;
        if seat.id.is_empty() {
            seat.id = config::new_id();
            let id = seat.id.clone();
            if let Err(e) = self.config.save() {
                self.here.turns.note(&format!("Settings are in effect but were not saved: {e:#}"));
            }
            return Some(id);
        }
        Some(seat.id.clone())
    }

    /// Whether the seats in the conversation may look things up in the other ones. Characters
    /// may not: they would know of what is outside their story.
    fn looks_back(&self) -> bool {
        self.here.past && !self.here.character
    }

    /// The conversation's file is the one of this id, which its seats' look at the others leaves out.
    fn filed(&mut self, id: u64) {
        if self.here.current.replace(id) != Some(id) && self.looks_back() {
            self.set_up();
        }
    }

    /// Set the seats up again as they are, after a change of what they may use.
    fn set_up(&mut self) {
        let seats = self.here.turns.seats().to_vec();
        self.reseat(&seats);
    }

    /// Give the conversation being worked on what it has its own say on, and where it came from.
    fn owns(&mut self, (own, wordings, origin): Says) {
        self.here.wordings = wordings;
        self.here.origin = origin;
        self.here.own.memories = own.memories;
        self.here.own.web = own.web;
        self.here.own.board = own.board;
        self.set_flow(own.flow);
        self.set_whispers(own.whispers);
        self.set_open_notes(own.open_notes);
        self.set_fair(own.fair);
        self.set_tag_space(own.tag_space);
        self.set_auto_run(own.auto_run);
    }

    fn written(&self) -> Written {
        let here = &self.here;
        written(&here.turns, &here.cast, &here.on, &here.projects, (here.character, here.past), here.says())
    }

    /// Have the summary written on, if lines have fallen out of what the seats are shown that it does not
    /// tell of yet. On a thread of its own: no reply waits for it. One at a time.
    fn summarise(&mut self) {
        let turns = &self.here.turns;
        if !turns.summary.on || self.here.summing.is_some() {
            return;
        }
        let (first, from) = (turns.first(), turns.summary.covers);
        if self.here.unsummed.as_ref().is_some_and(|(_, at)| first < at + summary::RETRY) {
            return;
        }
        if turns.stretch(from, first, 1).0.is_empty() {
            return;
        }
        let (messages, to) = turns.stretch(from, summary::until(first, turns.lines.len()), summary::STRETCH_CHARS);
        let prompt = Prompt::text(summary::asked(&turns.summary.text, &messages));
        let backend = match self.summariser() {
            Ok(backend) => backend,
            Err(e) => return self.here.unsummed = Some((format!("{e:#}"), first)),
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.here.summing = Some(Summing { to, stop: stop.clone() });
        let (send, wake, key) = (self.send.clone(), self.wake.clone(), self.here.key);
        std::thread::spawn(move || {
            let result = backend.reply(summary::SYSTEM, &prompt, &stop, &Uses::default());
            if !stop.load(Ordering::Relaxed) {
                let result = result.map(|answer| answer.text).map_err(|e| format!("{e:#}"));
                let _ = send.send(Event::Summed { key, run: stop, result });
                wake();
            }
        });
    }

    /// The agent that writes the summary, set up with nothing to look at and no tools.
    fn summariser(&self) -> anyhow::Result<Arc<dyn Backend>> {
        let seat = self.summed_by().context("Pick who writes it")?;
        let source = self.sources[seat.agent as usize].as_ref().map_err(|why| anyhow::anyhow!("{why}"))?;
        source.for_seat(seat, self.config.request_timeout_secs, Vec::new(), Reach::default(), &self.providers)
    }

    /// The agent in the settings that writes the summary of the conversation, if it is still there.
    pub fn summed_by(&self) -> Option<&Seat> {
        let writer = &self.here.turns.summary.writer;
        self.config.seats.iter().find(|seat| !writer.is_empty() && seat.id == *writer)
    }

    /// Whether the summary is being written on.
    pub fn summing(&self) -> bool {
        self.here.summing.is_some()
    }

    /// The summary came back, or did not.
    fn summed(&mut self, run: &Arc<AtomicBool>, result: Result<String, String>) {
        let Some(summing) = self.here.summing.take_if(|summing| Arc::ptr_eq(&summing.stop, run)) else { return };
        let text = result.map(|text| summary::tidied(&text));
        match text.and_then(|text| if text.is_empty() { Err("It wrote nothing".into()) } else { Ok(text) }) {
            Ok(text) => {
                self.here.unsummed = None;
                self.here.turns.summary.text = text;
                self.here.turns.summary.covers = summing.to;
                // There may be more than was sent at once.
                self.summarise();
            }
            Err(why) => self.here.unsummed = Some((why, self.here.turns.first())),
        }
    }

    /// A line was changed or taken away, the first of them at `index`: a summary being written on from it
    /// is dropped, and it is written again as far as `Turns` dropped it.
    fn sum_again(&mut self, index: usize) {
        self.here.summing.take_if(|summing| index < summing.to);
        self.summarise();
    }

    /// Have a summary of what the seats are no longer shown written and told them, or not, and by which
    /// agent of the settings (`None` leaves that as it is). Off, what is written stays. Without one picked
    /// yet it is that of a seat here, which is sent the conversation anyway.
    pub fn set_summary(&mut self, on: bool, writer: Option<&str>) {
        let here = || {
            let seats = self.here.turns.seats().iter().filter_map(|who| self.seat_of(*who));
            let known = |seat: &Seat| {
                let same = |own: &&Seat| !seat.id.is_empty() && own.id == seat.id || own.who() == seat.who();
                self.config.seats.iter().find(same).map(|own| own.name.clone())
            };
            seats.filter_map(known).next()
        };
        let pick = writer.map(str::to_string).or_else(|| if on && self.summed_by().is_none() { here() } else { None });
        if let Some(id) = pick.and_then(|name| self.agent_id(&name)) {
            self.here.turns.summary.writer = id;
        }
        self.here.turns.summary.on = on;
        self.here.summing = None;
        self.here.unsummed = None;
        self.summarise();
    }

    /// The user's own text for the summary, in place of `was`: refused if it was written on meanwhile, since
    /// what that added would be lost. An empty one has it written again.
    pub fn edit_summary(&mut self, was: &str, text: &str) -> anyhow::Result<()> {
        let text = summary::tidied(text);
        let summary = &mut self.here.turns.summary;
        if text == summary.text {
            return Ok(());
        }
        anyhow::ensure!(was == summary.text, "The summary was written on meanwhile");
        if text.is_empty() {
            *summary = summary.afresh();
        } else {
            (summary.text, summary.edited) = (text, true);
        }
        // What is being written goes on from the text before.
        self.here.summing = None;
        self.summarise();
        Ok(())
    }

    /// Have the summary written now: what is missing, also after it failed, or all of it again.
    pub fn write_summary(&mut self) {
        let turns = &mut self.here.turns;
        if turns.stretch(turns.summary.covers, turns.first(), 1).0.is_empty() {
            turns.summary = turns.summary.afresh();
        }
        self.here.summing = None;
        self.here.unsummed = None;
        self.summarise();
    }

    /// Set the seats in the conversation up to answer and to speak. `was` is who was in it
    /// before: only a newcomer that cannot join is worth a note.
    fn reseat(&mut self, was: &[Who]) {
        self.here.turns.exempt = self.here.cast.iter().filter(|seat| seat.exempt).map(Seat::who).collect();
        self.here.turns.reacting = self.here.cast.iter().filter(|seat| seat.reacts).map(Seat::who).collect();
        self.here.turns.groups = config::groups(&self.here.cast);
        self.here.turns.boarding = plugin::is_on(&self.config, plugin::board::ID) && self.here.own.board != Some(false);
        self.here.seated = seated(self.tables(), &self.config, &self.here.cast, self.here.turns.seats());
        for seat in self.here.seated.iter().filter(|seat| !was.contains(&seat.who)) {
            if let Err(problem) = &seat.backend {
                self.here.turns.note(&format!("{} cannot join: {problem}", seat.who.name()));
            }
        }
        self.revoice();
    }

    /// Load the voices of the conversation being worked on, if they are not loaded already. The
    /// voices are the call's: another conversation's are not loaded while a call goes on.
    fn revoice(&mut self) {
        if !self.revoicing || (self.live() && !self.calling()) {
            return;
        }
        // Only what the voices are made from: new instructions do not load them again.
        let voicing = voicing(&self.config, &self.here.cast, self.here.turns.seats());
        let now = voiced(&voicing);
        if now != self.voiced {
            self.voiced = now;
            self.voices_ready = false;
            let _ = self.voicing.send(Voicing::Reload(Box::new(voicing)));
        }
    }

    /// Put these seats at the table, with no word of it in the conversation.
    fn seat(&mut self, roster: Vec<Who>) {
        let was = self.here.turns.seats().to_vec();
        let actions = self.here.turns.set_seats(roster);
        self.act(actions);
        self.reseat(&was);
    }

    /// The seat somebody has in the conversation on screen.
    pub fn seat_of(&self, who: Who) -> Option<&Seat> {
        self.here.cast.iter().find(|seat| seat.who() == who)
    }

    /// A seat's colour in the window: grey for somebody the conversation does not know.
    pub fn colour_of(&self, who: Who) -> [u8; 3] {
        self.seat_of(who).map_or([200, 200, 200], |seat| seat.colour)
    }

    /// What the seat at this place in the cast is told when nobody is named, with `draft` as
    /// its settings: the others are those in the conversation now, as in `ask`.
    pub fn told(&self, place: usize, draft: &Seat) -> Option<Vec<Block>> {
        let was = self.here.cast.get(place)?.who();
        Some(self.telling(draft, was, false, &self.tables().opened(draft), prompt::blocks))
    }

    /// Put together what `seat` is told in the conversation being worked on, as `write` does it. `was` is
    /// who it is at the table, which a draft of it may call otherwise.
    fn telling<T>(&self, seat: &Seat, was: Who, solo: bool, open: &Open, write: fn(Who, &Told) -> T) -> T {
        let turns = &self.here.turns;
        let others: Vec<Who> = turns.seats().iter().copied().filter(|w| *w != was).collect();
        // Read each time: what the user changes counts from the next reply.
        let recalled =
            open.memories.as_ref().map(|(known, search)| Recalled { pinned: known.pinned(), search: *search });
        let told = Told {
            human: turns.me(),
            others: &others,
            solo,
            goes_on: turns.until_tagged,
            language: &self.config.reply_language,
            about: &self.config.about,
            connectors: &open.connectors,
            projects: &open.projects,
            past: open.past,
            memories: recalled.as_ref(),
            web: open.web,
            dice: open.dice,
            reminders: self.reminds(),
            board: turns.boarding,
            handoff: plugin::is_on(&self.config, "handoff"),
            commands: plugin::is_on(&self.config, plugin::commands::ID),
            brief: turns.brief(),
            general: &self.config.instructions,
            own: &seat.instructions,
            character: self.here.character,
            actions: turns.actions,
            files: seat.files,
            images: plugin::is_on(&self.config, plugin::images::ID),
            reacts: seat.reacts,
            whispers: self.whispers(),
            open_notes: self.open_notes(),
            groups: &turns.groups(),
            wordings: Some(&self.config.prompt),
            here: Some(&self.here.wordings),
        };
        write(seat.who(), &told)
    }

    /// What the seat at this place in the cast is sent with each reply, as things stand: a title and
    /// the text of each part.
    pub fn sent(&mut self, place: usize) -> Option<Vec<(&'static str, String)>> {
        self.tell_time();
        Some(self.here.turns.pieces(self.here.cast.get(place)?.who()))
    }

    /// The notes the seat at this place in the cast works from, oldest first, those its prompt has.
    pub fn notes(&self, place: usize) -> Option<Vec<turns::Note>> {
        Some(self.here.turns.notes(self.here.cast.get(place)?.who()))
    }

    /// Give the conversation on screen a seat of its own, copied from the one of this name in
    /// the settings, unless that one is hidden. If the name is taken here it gets a number,
    /// "Claude 2", or the name and voice the settings say (`config::recast`).
    pub fn add(&mut self, name: &str) {
        let offered = self.config.seat(Who::new(name)).is_some_and(|seat| self.providers.offered(seat));
        // What makes the seat's private memories its agent's, whatever either is called later.
        let _ = offered.then(|| self.agent_id(name));
        let Some(seat) = self.config.seat(Who::new(name)).filter(|seat| self.providers.offered(seat)).cloned() else {
            return;
        };
        let mut taken: Vec<String> = crate::turns::reserved(self.here.turns.me());
        taken.extend(self.here.cast.iter().map(|seat| seat.who().tag()));
        let here: Vec<&Seat> = self.here.turns.seats().iter().filter_map(|who| self.seat_of(*who)).collect();
        let roll = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0u8);
        let (name, voice) = config::recast(&seat, &here, &taken, &self.config.voices(), &self.config.auto, roll);
        let colour = if self.config.auto.colour { config::random_colour(&here, roll) } else { seat.colour };
        self.here.cast.push(Seat { name: name.clone(), voice, colour, enabled: true, ..seat });
        self.join(&name);
    }

    /// Change the seats of the conversation on screen: `seats` is its cast, edited, in the same
    /// order. A seat that a line names (`Turns::names`) keeps its name. Returns the names as they now are.
    pub fn edit(&mut self, seats: Vec<Seat>) -> Vec<String> {
        let was = self.here.turns.seats().to_vec();
        let mut actions = Vec::new();
        if seats.len() == self.here.cast.len() {
            for (i, new) in seats.into_iter().enumerate() {
                let old = self.here.cast[i].who();
                let mut taken: Vec<String> = crate::turns::reserved(self.here.turns.me());
                taken.extend(self.here.cast.iter().filter(|seat| seat.who() != old).map(|seat| seat.who().tag()));
                let name = config::plain_name(&new.name);
                let free = !name.is_empty() && !taken.contains(&crate::turns::tag(&name));
                let name = if free && !self.here.turns.names(old) { name } else { self.here.cast[i].name.clone() };
                // Whose memories it knows is not the page's to say.
                let id = self.here.cast[i].id.clone();
                self.here.cast[i] = Seat { name, enabled: true, groups: config::tags(&new.groups), id, ..new };
                let now = self.here.cast[i].who();
                actions.extend(self.here.turns.rename(old, now));
                if let Some(origin) = self.here.origin.as_mut().filter(|_| old != now) {
                    origin.rename(old.name(), now.name());
                }
            }
            self.act(actions);
            // Also when nobody was renamed: a model or a voice may have changed.
            self.reseat(&was);
        }
        self.here.cast.iter().map(|seat| seat.name.clone()).collect()
    }

    /// Seat those in the conversation on screen in this order, which is who answers first when
    /// nobody is named. A reply under way carries on, and nothing is loaded again.
    pub fn order(&mut self, names: &[String]) {
        let roster: Vec<Who> = names.iter().map(|name| Who::new(name)).collect();
        if self.here.turns.reorder(roster) {
            let at = |who: Who| self.here.turns.seats().iter().position(|seat| *seat == who);
            let mut seated = std::mem::take(&mut self.here.seated);
            seated.sort_by_key(|seat| at(seat.who));
            self.here.seated = seated;
        }
    }

    /// Bring back somebody who left the conversation on screen. Once somebody has spoken, the
    /// conversation says so.
    pub fn join(&mut self, name: &str) {
        let who = Who::new(name);
        let was = self.here.turns.seats().to_vec();
        if self.seat_of(who).is_none() || was.contains(&who) || was.len() >= self.config.max_seats {
            return;
        }
        if self.here.turns.said() {
            self.here.turns.join(who);
            self.reseat(&was);
        } else {
            self.seat(was.into_iter().chain([who]).collect());
        }
    }

    /// Take a seat out of the conversation on screen.
    pub fn leave(&mut self, name: &str) {
        let who = Who::new(name);
        let was = self.here.turns.seats().to_vec();
        if !was.contains(&who) {
            return;
        }
        if self.here.turns.said() {
            let actions = self.here.turns.leave(who);
            self.act(actions);
            self.reseat(&was);
        } else {
            // Nothing said yet: it was never here.
            self.here.cast.retain(|seat| seat.who() != who);
            self.seat(was.into_iter().filter(|seat| *seat != who).collect());
        }
        // No call with nobody at the table.
        if self.here.turns.seats().is_empty() {
            self.end_call_here();
        }
    }

    /// Set the instructions for the conversation on screen, which every seat in it is given
    /// from its next reply on.
    pub fn brief(&mut self, text: &str) {
        self.here.turns.set_brief(text);
    }

    /// Turn character mode on or off for the conversation on screen, from the next reply on.
    /// It leaves no line: the system prompt says what each seat is.
    pub fn set_character(&mut self, on: bool) {
        self.here.character = on;
        self.here.turns.actions &= on;
        self.set_up();
    }

    /// Let the seats in the conversation on screen look things up in the other ones or not, from
    /// the next reply on. It leaves no line: the system prompt says that they can.
    pub fn set_past(&mut self, on: bool) {
        self.here.past = on;
        self.set_up();
    }

    /// Have the seats in the conversation on screen know and propose memories or not, from the next
    /// reply on. It leaves no line: the system prompt says what they know.
    pub fn set_memories(&mut self, on: bool) {
        self.here.own.memories = (!on).then_some(false);
        self.set_up();
    }

    /// Have the seats in the conversation on screen shown the board and change it or not, from the next reply on.
    pub fn set_board(&mut self, on: bool) {
        self.here.own.board = (!on).then_some(false);
        self.set_up();
    }

    /// Your own text for the board, typed over `was`. What seats changed meanwhile stays.
    pub fn edit_board(&mut self, was: &str, text: &str) -> anyhow::Result<()> {
        self.here.turns.board.edit(was, text).map_err(anyhow::Error::msg)
    }

    /// Take back the change of the board that the line at `index` tells of.
    pub fn undo_board(&mut self, index: usize) -> anyhow::Result<()> {
        self.here.turns.undo_board(index).map_err(anyhow::Error::msg)
    }

    /// What that change did, line by line.
    pub fn board_change(&self, index: usize) -> anyhow::Result<Vec<(char, String)>> {
        let turns = &self.here.turns;
        turns.boarded(index).and_then(|id| turns.board.look(id)).map_err(anyhow::Error::msg)
    }

    /// Let the characters in the conversation on screen show what they do, between asterisks and
    /// not spoken, from the next reply on. Only in character mode. It leaves no line.
    pub fn set_actions(&mut self, on: bool) {
        self.here.turns.actions = on && self.here.character;
    }

    /// Give the conversation on screen its own way of running turns, or (`None`) the settings'
    /// again, from the next reply on. It leaves no line: the system prompt says what to do.
    pub fn set_flow(&mut self, flow: Option<Flow>) {
        self.here.own.flow = flow;
        self.here.turns.flow(flow.unwrap_or_else(|| self.config.flow()));
    }

    /// Have tags in the conversation on screen leave the floor to whoever waits or not, or (`None`)
    /// as the settings say, from the next reply on. It leaves no line.
    pub fn set_fair(&mut self, on: Option<bool>) {
        self.here.own.fair = on;
        self.here.turns.fair = on.unwrap_or(self.config.fair_rotation);
    }

    /// Have work handed off in the conversation on screen run without Run or not, or (`None`) as the
    /// settings say, where its project does not say. Work that waits already is left waiting.
    pub fn set_auto_run(&mut self, on: Option<bool>) {
        self.here.own.auto_run = on;
        self.run_queued();
    }

    /// The same for one project, or (`None`) as the conversation says.
    pub fn set_project_auto(&mut self, name: &str, on: Option<bool>) {
        if let Some(project) = self.here.projects.iter_mut().find(|p| p.name == name) {
            project.auto = on;
        }
        self.run_queued();
    }

    /// Have the seats in the conversation on screen encouraged to whisper to each other or not,
    /// or (`None`) as the settings say, from the next reply on. It leaves no line.
    pub fn set_whispers(&mut self, on: Option<bool>) {
        self.here.own.whispers = on;
    }

    /// Have the seats in the conversation on screen told that the user can read their notes or not, or
    /// (`None`) as the settings say, from the next reply on. It leaves no line.
    pub fn set_open_notes(&mut self, on: Option<bool>) {
        self.here.own.open_notes = on;
    }

    /// Have a tag picked in the conversation on screen get a space after it or not, or (`None`) as
    /// the settings say. It leaves no line.
    pub fn set_tag_space(&mut self, on: Option<bool>) {
        self.here.own.tag_space = on;
    }

    /// Word a block of what the seats in the conversation on screen are told: in the user's own
    /// words, the app's (`Some(None)`), or (`None`) as in the settings. From the next reply on; it
    /// leaves no line.
    pub fn set_wording(&mut self, key: &str, own: Option<Option<String>>) {
        if prompt::TEXTS.iter().all(|text| text.key != key) {
            return;
        }
        match own {
            None => self.here.wordings.remove(key),
            Some(own) => self.here.wordings.insert(key.into(), own.and_then(|own| prompt::kept(key, &own))),
        };
    }

    /// Whether the seats in the conversation are encouraged to whisper to each other.
    fn whispers(&self) -> bool {
        self.here.own.whispers.unwrap_or(self.config.whispers)
    }

    /// Whether the seats in the conversation are told that the user can read their notes.
    fn open_notes(&self) -> bool {
        self.here.own.open_notes.unwrap_or(self.config.open_notes)
    }

    /// Start afresh, with nobody in the conversation yet. The one left carries on with what it
    /// was doing, as text; a call in it carries on in the new one.
    pub fn new_conversation(&mut self) {
        let calling = self.calling();
        self.fresh();
        if calling {
            self.calling.store(self.here.key, Ordering::Relaxed);
        }
        self.seat(Vec::new());
    }

    /// Stop everything going on in an open conversation and close it, unwritten.
    fn discard(&mut self, key: Key) {
        let back = self.here.key;
        if !self.focus(key) {
            return;
        }
        self.end_call_here();
        self.cut();
        for (_, stop) in &self.here.running {
            stop.store(true, Ordering::Relaxed);
        }
        if back == key {
            self.new_conversation();
        } else {
            self.focus(back);
        }
        self.parked.retain(|c| c.key != key);
    }

    /// Start afresh with the seats that are in conversation `id` now, its instructions and its
    /// connectors, copied: nothing said in it comes along. A call that is running carries on.
    pub fn new_like(&mut self, id: u64) {
        let (cast, seats, brief, on, projects, (character, actions, past, own), summary) =
            if self.here.current == Some(id) {
                let seats = self.here.turns.seats().to_vec();
                let brief = self.here.turns.brief().to_owned();
                (
                    self.here.cast.clone(),
                    seats,
                    brief,
                    Some(self.here.on.clone()),
                    self.here.projects.clone(),
                    (self.here.character, self.here.turns.actions, self.here.past, self.here.says()),
                    self.here.turns.summary.afresh(),
                )
            } else {
                match history::load(&self.folder(), id) {
                    Ok(loaded) => {
                        let mut turns = Turns::new(self.config.reply_cap, Vec::new());
                        let _ = turns.load(loaded.lines);
                        let brief = turns.brief().to_owned();
                        let seats = loaded.seats.unwrap_or_default();
                        let says = (loaded.own, loaded.wordings, loaded.origin);
                        let own = (loaded.character, loaded.actions, loaded.past, says);
                        (loaded.cast, seats, brief, loaded.connectors, loaded.projects, own, loaded.summary.afresh())
                    }
                    Err(e) => return self.here.turns.note(&format!("{e:#}")),
                }
            };
        self.keep();
        self.leave_empty();
        self.new_conversation();
        if let Some(on) = on {
            self.here.on = on;
        }
        self.here.projects = projects;
        // What may run by itself was said of the other conversation.
        for project in &mut self.here.projects {
            project.commands.clear();
            project.commands_auto = false;
        }
        self.here.character = character;
        self.here.past = past;
        self.here.turns.summary = summary;
        self.set_actions(actions);
        self.owns(own);
        let find = |who: &Who| cast.iter().find(|seat| seat.who() == *who).cloned();
        self.here.cast = seats.iter().filter_map(find).take(self.config.max_seats).collect();
        self.seat(self.here.cast.iter().map(Seat::who).collect());
        self.here.turns.set_brief(&brief);
        self.list_now();
    }

    /// Start afresh with a scenario's characters as its seats: each a copy of the seat in the
    /// settings named in `agents`, at the same place, with the character's name and text as its
    /// instructions. The user takes the place of the one at `plays`. Those at the places
    /// in `gone` are left out: they get no seat, and the others are told so. The shared rules and
    /// the `modifiers` ticked become the conversation's.
    pub fn scenario(
        &mut self,
        scenario: &crate::scenario::Scenario,
        agents: &[String],
        modifiers: &[usize],
        plays: Option<usize>,
        gone: &[usize],
    ) {
        let plays = plays.filter(|i| !gone.contains(i));
        let me = self.here.turns.me().to_owned();
        let reserved = crate::turns::reserved(&me);
        // The user's own character takes no seat, and may have the user's name.
        let seated = |i: usize| Some(i) != plays && !gone.contains(&i);
        let others = || scenario.characters.iter().enumerate().filter(|(i, _)| seated(*i));
        if let Some((_, (name, _))) = others().find(|(_, (name, _))| reserved.contains(&crate::turns::tag(name))) {
            return self.here.turns.note(&format!("Not imported: no seat may be called {name}"));
        }
        let seats = others().count();
        if seats == 0 {
            return self.here.turns.note("Not started: there is nobody left to play");
        }
        if seats > self.config.max_seats {
            return self.here.turns.note(&format!(
                "Not imported: {} characters, and a conversation holds {} seats (see Settings)",
                seats, self.config.max_seats
            ));
        }
        let mut cast: Vec<Seat> = Vec::new();
        let voices = self.config.voices();
        for (i, (name, text)) in others() {
            let agent = agents.get(i).map(String::as_str).unwrap_or_default();
            let Some(seat) = self.config.seat(Who::new(agent)).filter(|seat| self.providers.offered(seat)).cloned()
            else {
                return self.here.turns.note(&format!("Not imported: there is no agent {agent} for {name}"));
            };
            let here: Vec<&Seat> = cast.iter().collect();
            let roll = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), i);
            // Only the voice is picked: the character keeps its name. The agent's own stays if it fits.
            let gender = scenario.genders.get(i).copied().unwrap_or_default();
            let fitting: Vec<String> = voices.iter().filter(|voice| gender.fits(voice)).cloned().collect();
            let when = if gender.fits(&seat.voice) { config::Recast::Clash } else { config::Recast::Always };
            let keep = config::Auto { when, ..self.config.auto.clone() };
            let (_, voice) = config::recast(&seat, &here, &[], &fitting, &keep, roll);
            let colour = if self.config.auto.colour { config::random_colour(&here, roll) } else { seat.colour };
            let groups = config::tags(scenario.groups.get(i).map_or(&[][..], Vec::as_slice));
            let instructions = text.clone();
            // A character is not the agent that plays it: it has none of its memories.
            let id = String::new();
            cast.push(Seat { name: name.clone(), voice, colour, enabled: true, instructions, groups, id, ..seat });
        }
        let mine = plays.and_then(|i| scenario.characters.get(i));
        let brief = scenario.brief(&me, modifiers, plays, gone);
        self.keep();
        self.leave_empty();
        self.new_conversation();
        self.here.cast = cast;
        self.here.character = true;
        self.set_actions(scenario.actions);
        self.seat(self.here.cast.iter().map(Seat::who).collect());
        self.here.turns.set_brief(&brief);
        self.list_now();
        if let Some(id) = self.here.current {
            self.rename(id, &scenario.title);
        }
        if let Some((name, text)) = mine {
            self.here.turns.note(&format!("You play {name}. Only you see this:\n\n{text}"));
        }
    }

    /// Say which scenario the conversation on screen came from, and what was picked as it started, or that it came
    /// from none.
    pub fn came_from(&mut self, origin: Option<Origin>) {
        self.here.origin = origin;
    }

    /// Tie the conversation on screen, from before it kept where it came from, to a scenario, as its texts
    /// tell. False if none of its seats is a character of that.
    pub fn tie_scenario(&mut self, id: &str, scenario: &Scenario) -> bool {
        let cast: Vec<_> = self.here.cast.iter().map(|seat| (&seat.name[..], &seat.instructions[..])).collect();
        let origin = Origin::guess(id, scenario, &cast, self.here.turns.brief(), self.here.turns.me());
        let tied = origin.is_some();
        self.here.origin = origin.or(self.here.origin.take());
        tied
    }

    /// The texts of the conversation on screen as `scenario`, the one it came from, has them now.
    pub fn scenario_texts(&self, scenario: &Scenario) -> anyhow::Result<Texts> {
        let cast: Vec<&str> = self.here.cast.iter().map(|seat| &seat.name[..]).collect();
        let origin = self.here.origin.as_ref().context("this conversation came from no scenario")?;
        origin.texts(scenario, &cast, self.here.turns.me())
    }

    /// New conversation: start afresh and list it at once. One on screen that is listed with
    /// nothing said in it yet is kept instead of a second.
    pub fn new_listed(&mut self) {
        if self.here.current.is_some() && !history::said(&self.here.turns.lines) {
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
        let id = self.new_id();
        let kept = history::Kept {
            lines: &self.here.turns.lines,
            seats: self.here.turns.seats(),
            cast: &self.here.cast,
            connectors: &self.here.on,
            projects: &self.here.projects,
            character: self.here.character,
            actions: self.here.turns.actions,
            past: self.here.past,
            own: self.here.own,
            wordings: &self.here.wordings,
            origin: self.here.origin.as_ref(),
            summary: &self.here.turns.summary,
            board: &self.here.turns.board,
        };
        match history::create(&self.folder(), id, kept) {
            Ok(summary) => {
                self.filed(id);
                self.history.insert(0, summary);
                self.here.saved = self.written();
            }
            Err(e) => self.here.turns.note(&format!("This conversation was not saved: {e:#}")),
        }
    }

    /// Remove the conversation on screen from the list if nothing was put in it (`history::drop_empty`,
    /// which goes by its file: `keep` it first), when the settings say not to keep those.
    fn leave_empty(&mut self) {
        let Some(id) = self.here.current else { return };
        // What could not be written is not in the file.
        let used = !self.here.attached.is_empty() || history::said(&self.here.turns.lines);
        if self.config.keep_empty || used {
            return;
        }
        if history::drop_empty(&self.folder(), id) {
            self.history.retain(|s| s.id != id);
            self.here.current = None;
        }
    }

    /// Work on a saved conversation, in place of the one being worked on: that one's call ends,
    /// and anything else going on in it carries on. One already open is taken as it is.
    pub fn open(&mut self, id: u64) {
        if self.here.current == Some(id) {
            return;
        }
        self.end_call_here();
        // A seat that came or went a moment ago is written before the conversation is left.
        self.keep();
        self.leave_empty();
        if let Some(key) = self.parked.iter().find(|c| c.current == Some(id)).map(|c| c.key) {
            self.focus(key);
            return;
        }
        self.fresh();
        self.load(id);
    }

    /// Read a saved conversation into the new, empty one being worked on.
    fn load(&mut self, id: u64) {
        match history::load(&self.folder(), id) {
            Ok(loaded) => {
                let actions = self.here.turns.load(loaded.lines);
                self.act(actions);
                // Its own seats: one that has none opens with nobody in it.
                self.here.cast = loaded.cast;
                // A file that does not say (an imported one) has what a new conversation has.
                self.here.on = loaded.connectors.unwrap_or_else(|| self.connectors.defaults());
                self.here.projects = loaded.projects;
                self.here.current = Some(id);
                self.here.character = loaded.character;
                self.here.past = loaded.past;
                self.here.turns.summary = loaded.summary;
                self.here.turns.board = loaded.board;
                self.set_actions(loaded.actions);
                self.owns((loaded.own, loaded.wordings, loaded.origin));
                let seats = loaded.seats.unwrap_or_default();
                self.seat(seats.into_iter().filter(|who| self.seat_of(*who).is_some()).collect());
            }
            Err(e) => self.here.turns.note(&format!("{e:#}")),
        }
        self.here.stamped = self.here.turns.lines.len();
        self.here.saved = self.written();
    }

    /// Read the conversation list again, after conversations were added to the folder.
    pub fn reload_history(&mut self) {
        self.history = history::list(&self.folder());
    }

    pub fn delete(&mut self, id: u64) {
        if let Err(e) = history::delete(&self.folder(), id) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        self.history.retain(|s| s.id != id);
        let open = std::iter::once(&self.here).chain(&self.parked).find(|c| c.current == Some(id)).map(|c| c.key);
        if let Some(key) = open {
            self.discard(key);
        }
    }

    /// Move a conversation out of the main list, or back into it. It stays open if it is.
    pub fn archive(&mut self, id: u64, archived: bool) {
        if let Err(e) = history::archive(&self.folder(), id, archived) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.archived = archived;
        }
    }

    /// Keep a conversation from the seats of other ones, or let them look things up in it again.
    pub fn withhold(&mut self, id: u64, withheld: bool) {
        if let Err(e) = history::withhold(&self.folder(), id, withheld) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.withheld = withheld;
        }
    }

    /// Let a conversation's messages come without a sound, or with one again. Its calls are heard
    /// either way.
    pub fn mute(&mut self, id: u64, muted: bool) {
        if let Err(e) = history::mute(&self.folder(), id, muted) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.muted = muted;
        }
    }

    /// List a conversation above the others, or among them again. It keeps its folder.
    pub fn pin(&mut self, id: u64, pinned: bool) {
        if let Err(e) = history::pin(&self.folder(), id, pinned) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.pinned = pinned;
        }
    }

    /// Put a conversation in the folder of the list called this, or in none if it is empty. A folder
    /// there already keeps its spelling, case ignored.
    pub fn file_under(&mut self, id: u64, folder: &str) {
        let folder = self.folder_called(folder);
        self.put_under(id, folder.as_deref());
    }

    /// The folder meant by a typed name: one there already by that name, else a new one.
    fn folder_called(&self, name: &str) -> Option<String> {
        let name = config::folder(name)?;
        let same = |there: &&String| there.to_lowercase() == name.to_lowercase();
        Some(self.history.iter().filter_map(|s| s.folder.as_ref()).find(same).cloned().unwrap_or(name))
    }

    fn put_under(&mut self, id: u64, folder: Option<&str>) {
        if let Err(e) = history::file_under(&self.folder(), id, folder) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.folder = folder.map(str::to_string);
        }
    }

    /// Give a folder of the list another name; with that of another folder, the two become one. With
    /// an empty name it is taken apart: what was in it is in none.
    pub fn rename_folder(&mut self, from: &str, to: &str) {
        let is_from = |folder: &str| folder.to_lowercase() == from.to_lowercase();
        let to = match config::folder(to) {
            // Only its spelling changes.
            Some(to) if is_from(&to) => Some(to),
            _ => self.folder_called(to),
        };
        let inside = self.history.iter().filter(|s| s.folder.as_deref().is_some_and(is_from));
        for id in inside.map(|s| s.id).collect::<Vec<_>>() {
            self.put_under(id, to.as_deref());
        }
    }

    /// Give a conversation these tags in place of those it has.
    pub fn tag(&mut self, id: u64, tags: &[String]) {
        let tags = config::tags(tags);
        if let Err(e) = history::tag(&self.folder(), id, &tags) {
            self.here.turns.note(&format!("{e:#}"));
            return;
        }
        if let Some(listed) = self.history.iter_mut().find(|s| s.id == id) {
            listed.tags = tags;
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
            Err(e) => self.here.turns.note(&format!("{e:#}")),
        }
    }

    /// Put edited settings into effect and write them to `roundtable.toml`. False if they
    /// could not be written.
    pub fn apply(&mut self, mut new: Config) -> bool {
        // An agent may have been given its id since the page read the settings.
        for old in self.config.seats.iter().filter(|old| !old.id.is_empty()) {
            if !new.seats.iter().any(|seat| seat.id == old.id)
                && let Some(seat) = new.seats.iter_mut().find(|seat| seat.id.is_empty() && seat.who() == old.who())
            {
                seat.id = old.id.clone();
            }
        }
        new.tidy();
        new.reply_cap = new.reply_cap.clamp(1, config::MAX_REPLY_CAP);
        new.stt.languages.retain(|l| !l.is_empty());
        // The switches may have moved while the settings were open.
        (new.mic, new.sound) = (self.config.mic, self.config.sound);
        let old = std::mem::replace(&mut self.config, new);
        self.set_volumes(self.config.volume, self.config.sound_volume);
        if self.desk.is_some() != asks_the_app(&self.config) {
            self.desk = desk(&self.config);
        }
        // Before the voices are looked at again, which a call would keep as they are.
        self.listen();
        self.each(|engine| {
            let was = engine.here.turns.seats().to_vec();
            // A conversation keeps its own seats, whatever the settings now say, but a timeout
            // may have changed.
            engine.reseat(&was);
            engine.here.turns.cap = engine.config.reply_cap;
            let flow = engine.here.own.flow.unwrap_or_else(|| engine.config.flow());
            engine.here.turns.flow(flow);
            engine.here.turns.fair = engine.here.own.fair.unwrap_or(engine.config.fair_rotation);
            engine.run_queued();
            engine.here.turns.set_me(&engine.config.me());
        });
        let new = &self.config;
        if let Some(listening) = &self.listening
            && new.stt != old.stt
        {
            let _ = listening.changes.send(new.stt.clone());
        }
        match new.save() {
            Ok(()) => true,
            Err(e) => {
                self.here.turns.note(&format!("Settings are in effect but were not saved: {e:#}"));
                false
            }
        }
    }

    /// Names of the MCP servers a seat would be allowed in the conversation on screen, for
    /// showing what it is told.
    pub fn connectors_for(&self, seat: &Seat) -> Vec<String> {
        self.tables().allowed(seat)
    }

    /// Whether a seat's replies come from a model that is offered tools.
    pub fn takes_tools(&self, seat: &Seat) -> bool {
        !self.tables().toolless(seat)
    }

    /// The same in a new conversation.
    pub fn connectors_new(&self, seat: &Seat) -> Vec<String> {
        Tables { on: &self.connectors.defaults(), ..self.tables() }.allowed(seat)
    }

    /// Every connector, whether it is on in the conversation on screen, and who there may use it.
    pub fn connected(&self) -> Vec<Connected> {
        let tables = self.tables();
        let seats: Vec<&Seat> = self.here.turns.seats().iter().filter_map(|who| self.seat_of(*who)).collect();
        let open: Vec<Vec<String>> = seats.iter().map(|seat| tables.open(seat)).collect();
        let one = |name: String| {
            let uses = |(seat, open): (&&Seat, &Vec<String>)| {
                open.contains(&name).then(|| (seat.who(), !seat.without.contains(&name)))
            };
            Connected {
                on: self.here.on.contains(&name),
                seats: seats.iter().zip(&open).filter_map(uses).collect(),
                name,
            }
        };
        self.connectors.names().into_iter().map(one).collect()
    }

    /// Turn these connectors on in the conversation on screen, and the others off. Nothing in
    /// the conversation says so: each seat is told what it may use with its next reply.
    pub fn set_connectors(&mut self, on: &[String]) {
        self.here.on = self.connectors.names().into_iter().filter(|name| on.contains(name)).collect();
        let was = self.here.turns.seats().to_vec();
        self.reseat(&was);
    }

    /// Let the seats in the conversation on screen read this folder. Nothing in the conversation
    /// says so: each seat is told what it may read with its next reply.
    pub fn add_project(&mut self, path: &std::path::Path) {
        if self.here.projects.iter().any(|p| p.path == path) {
            return;
        }
        self.here.projects.push(Project::of(path, &self.here.projects));
        let was = self.here.turns.seats().to_vec();
        self.reseat(&was);
    }

    /// Whether work can be handed off; with Code hand-off turned off, a note says so.
    fn may_hand(&mut self) -> bool {
        let may = plugin::is_on(&self.config, "handoff");
        if !may {
            self.here.turns.note("Not run: Code hand-off is off. Turn it on under Settings, Plugins.");
        }
        may
    }

    /// Keep the memory proposed at this line, as you worded it: for everyone, or for the seat's agent
    /// alone. It counts from the next reply.
    pub fn keep_memory(&mut self, index: usize, text: &str, shared: bool, pinned: bool) -> anyhow::Result<()> {
        let (by, ..) = self.here.turns.proposed(index).context("that is settled already")?;
        self.remember(text, (!shared).then_some(by), pinned, by.name())?;
        self.here.turns.kept(index, &memories::plain(text), shared);
        Ok(())
    }

    /// Do not keep the memory proposed at this line. It is not proposed again here.
    pub fn drop_memory(&mut self, index: usize) {
        self.here.turns.dismissed(index);
    }

    /// Remember something for everyone, or for the agent of one seat in the conversation.
    pub fn remember(&mut self, text: &str, whose: Option<Who>, pinned: bool, by: &str) -> anyhow::Result<()> {
        crate::workspace::allowed(Actor::User, Op::Remember)?;
        anyhow::ensure!(self.remembers(), "memories are not used in this conversation");
        let owner = |who: Who| {
            let seat = self.seat_of(who).filter(|seat| !seat.id.is_empty());
            let seat = seat.with_context(|| format!("{} cannot have memories of its own here", who.name()))?;
            // By its name in the settings, which the seat here need not have.
            let agent = self.config.seats.iter().find(|agent| agent.id == seat.id).unwrap_or(seat);
            anyhow::Ok(memories::Owner { id: seat.id.clone(), name: agent.name.clone() })
        };
        let owner = whose.map(owner).transpose()?;
        let new = memories::New { text: text.into(), owner, pinned, by: by.into(), conversation: self.here.current };
        memories::add(&self.config.base, new).map(|_| ())
    }

    /// Whether work a seat hands to this project runs without you pressing Run: as the project says,
    /// else the conversation, else the settings.
    pub fn runs_alone(&self, project: &Project) -> bool {
        let on = project.auto.or(self.here.own.auto_run).unwrap_or(self.config.handoff_auto);
        on && plugin::is_on(&self.config, "handoff")
    }

    /// Run what is queued in projects where nothing runs: two at once would change the same files and
    /// go on in the same session. What is not to run by itself, or no more of it, waits for you.
    fn run_queued(&mut self) {
        for index in std::mem::take(&mut self.here.turns.queued) {
            if self.here.turns.asked_command(index).is_some() {
                self.run_queued_command(index);
                continue;
            }
            let turns = &self.here.turns;
            let Some((_, turns::Job::Asked, name, _)) = turns.task(index) else { continue };
            let same = |other: &str| other.eq_ignore_ascii_case(name);
            if !self.here.projects.iter().any(|p| same(&p.name) && self.runs_alone(p)) {
                continue;
            }
            if self.busy_in(name) {
                self.here.turns.queued.push(index);
            } else if turns.handed_since_you() < MAX_ALONE {
                self.run_task(index);
            } else if !turns.since_you().iter().any(|line| line.text == ENOUGH) {
                self.here.turns.note(ENOUGH);
            }
        }
    }

    /// The task or command at this line, if it is one.
    fn asks_to_run(&self, index: usize) -> Option<(Who, turns::Job, &str, &str)> {
        self.here.turns.task(index).or_else(|| self.here.turns.asked_command(index))
    }

    /// Whether a task or a command is running in this project.
    fn busy_in(&self, project: &str) -> bool {
        let there = |at: usize| self.asks_to_run(at).is_some_and(|(_, _, name, _)| name.eq_ignore_ascii_case(project));
        self.here.running.iter().any(|(at, _)| there(*at))
    }

    /// Whether this command runs in this project without you pressing Run: you allowed that very one, or all of them.
    /// The one place that says so.
    pub fn may_command(&self, project: &Project, command: &str) -> bool {
        let allowed = project.commands_auto || project.commands.iter().any(|allowed| allowed == command);
        allowed && plugin::is_on(&self.config, plugin::commands::ID)
    }

    /// Run the command at this line, as `run_queued`.
    fn run_queued_command(&mut self, index: usize) {
        let turns = &self.here.turns;
        let Some((_, turns::Job::Asked, name, command)) = turns.asked_command(index) else { return };
        if !self.here.projects.iter().any(|p| p.name.eq_ignore_ascii_case(name) && self.may_command(p, command)) {
            return;
        }
        if self.busy_in(name) {
            self.here.turns.queued.push(index);
        } else if turns.commanded_since_you() < MAX_COMMANDS_ALONE {
            if let Err(e) = self.run_command(index) {
                self.here.turns.note(&format!("{e:#}"));
            }
        } else if !turns.since_you().iter().any(|line| line.text == ENOUGH_COMMANDS) {
            self.here.turns.note(ENOUGH_COMMANDS);
        }
    }

    /// Let the command at this line run, once you have read it.
    pub fn run_command(&mut self, index: usize) -> anyhow::Result<()> {
        anyhow::ensure!(plugin::is_on(&self.config, plugin::commands::ID), "Turn on Commands under Settings, Plugins");
        let Some((_, turns::Job::Asked, name, command)) = self.here.turns.asked_command(index) else {
            anyhow::bail!("That command does not wait any more");
        };
        let project = self.here.projects.iter().find(|p| p.name.eq_ignore_ascii_case(name));
        let folder = project.with_context(|| format!("There is no project {name} in this conversation"))?.path.clone();
        anyhow::ensure!(!self.busy_in(name), "Something else is running in {name}: run this once it is done");
        let (command, name) = (command.to_string(), name.to_string());
        self.here.turns.queued.retain(|at| *at != index);
        self.here.turns.set_job(index, turns::Job::Running);
        let stop = Arc::new(AtomicBool::new(false));
        self.here.running.push((index, stop.clone()));
        let (send, wake, key) = (self.send.clone(), self.wake.clone(), self.here.key);
        std::thread::spawn(move || {
            let result = commands::run(&command, &folder, commands::LIMIT, &stop);
            let result = result.map(|text| handoff::Report { text, session: None, usage: None, spent: None });
            let _ = send.send(Event::Worked { key, run: stop, project: name, result });
            wake();
        });
        Ok(())
    }

    /// Let the command at this line run, and from now on the very same one in this project without asking.
    pub fn always_command(&mut self, index: usize) -> anyhow::Result<()> {
        let Some((_, turns::Job::Asked, name, command)) = self.here.turns.asked_command(index) else {
            anyhow::bail!("That command does not wait any more");
        };
        let (name, command) = (name.to_string(), command.to_string());
        let project = self.here.projects.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name));
        let project = project.with_context(|| format!("There is no project {name} in this conversation"))?;
        if !project.commands.contains(&command) {
            project.commands.push(command);
        }
        if !self.busy_in(&name) {
            return self.run_command(index);
        }
        if !self.here.turns.queued.contains(&index) {
            self.here.turns.queued.push(index);
        }
        Ok(())
    }

    /// Whether seats run any command in a project without you pressing Run. What waits already still does.
    pub fn set_commands_auto(&mut self, name: &str, on: bool) {
        if let Some(project) = self.here.projects.iter_mut().find(|p| p.name == name) {
            project.commands_auto = on;
        }
    }

    /// Have this command ask again in a project.
    pub fn forget_command(&mut self, name: &str, command: &str) {
        if let Some(project) = self.here.projects.iter_mut().find(|p| p.name == name) {
            project.commands.retain(|allowed| allowed != command);
        }
    }

    /// Let the task at this line run, and from now on what is handed to its project without asking.
    pub fn always_run(&mut self, index: usize) {
        let Some((_, turns::Job::Asked, name, _)) = self.here.turns.task(index) else { return };
        let same = |other: &str| other.eq_ignore_ascii_case(name);
        let busy = self.busy_in(name);
        if let Some(project) = self.here.projects.iter_mut().find(|p| same(&p.name)) {
            project.auto = Some(true);
        }
        if !busy {
            self.run_task(index);
        } else if !self.here.turns.queued.contains(&index) {
            self.here.turns.queued.push(index);
        }
    }

    /// Let the task at this line run, once you have read it.
    pub fn run_task(&mut self, index: usize) {
        let Some((_, crate::turns::Job::Asked, project, _)) = self.here.turns.task(index) else { return };
        let project = project.to_string();
        if !self.may_hand() {
            return;
        }
        if !self.here.projects.iter().any(|p| p.name.eq_ignore_ascii_case(&project)) {
            self.here.turns.set_job(index, crate::turns::Job::Dropped);
            return self.here.turns.note(&format!("There is no project {project} in this conversation."));
        }
        self.here.turns.queued.retain(|at| *at != index);
        self.here.turns.set_job(index, crate::turns::Job::Running);
        self.start(index);
    }

    /// Do not run the task at this line, or stop it if it is running.
    pub fn drop_task(&mut self, index: usize) {
        if let Some((_, stop)) = self.here.running.iter().find(|(at, _)| *at == index) {
            stop.store(true, Ordering::Relaxed);
        } else {
            self.here.turns.queued.retain(|at| *at != index);
            self.here.turns.set_job(index, crate::turns::Job::Dropped);
        }
    }

    /// Hand work to a project's code agent yourself: it runs at once.
    pub fn hand(&mut self, project: &str, text: &str) {
        if !self.here.projects.iter().any(|p| p.name == project) || !self.may_hand() {
            return;
        }
        if let Some(index) = self.here.turns.hand(project, text) {
            self.start(index);
        }
    }

    /// Have the code agent of its project do the running task at this line.
    fn start(&mut self, index: usize) {
        let Some((by, _, name, text)) = self.here.turns.task(index) else { return };
        let Some(project) = self.here.projects.iter().find(|p| p.name.eq_ignore_ascii_case(name)).cloned() else {
            return;
        };
        let by = if by == crate::turns::HUMAN { self.here.turns.me() } else { by.name() };
        let prompt = handoff::prompt(by, self.here.turns.me(), text);
        let stop = Arc::new(AtomicBool::new(false));
        self.here.running.push((index, stop.clone()));
        let limit = Duration::from_secs(self.config.handoff_timeout_mins.max(1) * 60);
        let (send, wake, key) = (self.send.clone(), self.wake.clone(), self.here.key);
        std::thread::spawn(move || {
            let result = handoff::run(&project, &prompt, limit, &stop).map_err(|e| format!("{e:#}"));
            let _ = send.send(Event::Worked { key, run: stop, project: project.name, result });
            wake();
        });
    }

    /// Who does the work handed to a project. Its session, model and thinking are the other
    /// coder's, so they go.
    pub fn set_coder(&mut self, name: &str, coder: crate::project::Coder) {
        if let Some(project) = self.here.projects.iter_mut().find(|p| p.name == name)
            && project.coder != coder
        {
            project.coder = coder;
            project.model.clear();
            project.thinking.clear();
            project.session = None;
            project.spent = None;
            project.fork = false;
        }
    }

    /// The model work handed to a project is done with, and how much it thinks. Empty leaves
    /// either to the coder's own settings.
    pub fn tune_coder(&mut self, name: &str, model: &str, thinking: &str) {
        if let Some(project) = self.here.projects.iter_mut().find(|p| p.name == name) {
            project.model = model.trim().to_string();
            project.thinking = thinking.trim().to_string();
        }
    }

    /// The Claude Code sessions of a project's folder, newest first.
    pub fn sessions_of(&self, name: &str) -> Vec<crate::project::Session> {
        self.here
            .projects
            .iter()
            .find(|p| p.name == name)
            .map(|p| crate::project::sessions(&p.path))
            .unwrap_or_default()
    }

    /// The session work handed to a project goes on in: one of Claude Code's, the last one of
    /// Codex, or none for a new one. With `fork` the next hand-off starts a session of its own
    /// from it.
    pub fn tie(&mut self, name: &str, session: Option<String>, fork: bool) {
        if let Some(project) = self.here.projects.iter_mut().find(|p| p.name == name) {
            let session = session.filter(|id| !id.trim().is_empty());
            project.fork = fork && session.is_some();
            // What a session took is known only of the one it already had.
            if project.session != session {
                project.session = session;
                project.spent = None;
            }
        }
    }

    /// Stop the seats reading a project, by name.
    pub fn remove_project(&mut self, name: &str) {
        self.here.projects.retain(|p| p.name != name);
        let was = self.here.turns.seats().to_vec();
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
        self.each(|engine| {
            let here = &mut engine.here;
            here.on = here.on.iter().filter_map(now).collect();
            for seat in &mut here.cast {
                seat.without = seat.without.iter().filter_map(now).collect();
            }
            if !here.turns.said() {
                let fresh = links.iter().filter(|link| link.was.is_empty() && link.default);
                here.on.extend(fresh.map(|link| link.name.trim().to_string()));
            }
            let was = here.turns.seats().to_vec();
            engine.reseat(&was);
        });
        Ok(())
    }

    /// Whether an agent's CLI was found when the app started, which is when it is looked for.
    pub fn has_cli(&self, agent: Agent) -> bool {
        matches!(self.sources[agent as usize], Ok(Source::Cli(_)))
    }

    /// An agent's CLI, to ask it which models it has. An error says why there is none.
    pub fn cli(&self, agent: Agent) -> Result<Cli, String> {
        match &self.sources[agent as usize] {
            Ok(Source::Cli(cli)) => Ok((**cli).clone()),
            Ok(_) => Err(format!("{} has no CLI", agent.name())),
            Err(problem) => Err(problem.clone()),
        }
    }

    /// The model a seat names, else the default of its CLI once that is known.
    fn model_of(&self, seat: &Seat) -> String {
        let default = match &self.sources[seat.agent as usize] {
            Ok(Source::Cli(cli)) if seat.model.trim().is_empty() => cli.default_model(),
            _ => None,
        };
        default.unwrap_or_else(|| seat.model.clone())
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

    /// The agent and model a seat's replies come from, as `Line::by` keeps it. A CLI's default is
    /// named once the CLI has said which it is.
    pub fn played_by(&self, seat: &Seat) -> String {
        self.providers.played_by(&Seat { model: self.model_of(seat), ..seat.clone() })
    }

    /// How full each seat's context was at its last reply, and the most its model takes: as said
    /// with that reply, else as its server or CLI has said since, else as the user set it.
    pub fn held(&self) -> Vec<(Who, turns::Held)> {
        let full = |(who, held): (Who, turns::Held)| {
            let seat = self.seat_of(who);
            let window = held.window.or_else(|| self.capacity(seat?)).or_else(|| seat?.context);
            (who, turns::Held { window, ..held })
        };
        self.here.turns.held_by().into_iter().map(full).collect()
    }

    /// The most the model of a seat takes, as far as is known without asking: from Codex's list, its
    /// server's, or the last reply of the same agent and model in a conversation that is open.
    pub fn capacity(&self, seat: &Seat) -> Option<u64> {
        // A line from before the CLI had said its default names the agent alone.
        let by = [self.played_by(seat), self.providers.played_by(seat)];
        let said = || {
            let open = std::iter::once(&self.here).chain(&self.parked);
            let mut lines = open.flat_map(|c| c.turns.lines.iter().rev());
            lines.find_map(|line| line.held.filter(|_| by.contains(&line.by))?.window)
        };
        let listed = match seat.agent {
            Agent::Gpt => backend::codex_window(&self.model_of(seat)),
            agent if Agent::SEATED.contains(&agent) => None,
            _ => self.server_of(seat).and_then(|server| {
                let model = if seat.model.trim().is_empty() { &server.model } else { &seat.model };
                api::size(&server, model)
            }),
        };
        listed.or_else(said)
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
        self.each(|engine| {
            let was = engine.here.turns.seats().to_vec();
            engine.reseat(&was);
        });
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
            Err(e) => self.here.turns.note(&format!("{e:#}")),
        }
        match Connectors::load(&self.config.base) {
            Ok(connectors) => self.connectors = connectors,
            Err(e) => self.here.turns.note(&format!("{e:#}")),
        }
        self.each(|engine| {
            let was = engine.here.turns.seats().to_vec();
            engine.reseat(&was);
        });
        self.reload_history();
    }

    /// Keep the mic and sound switches in `roundtable.toml` for next time.
    fn remember_switches(&mut self) {
        // A phone's switches are its call's.
        if self.switches.is_some() {
            return;
        }
        self.config.mic = self.mic_on;
        self.config.sound = self.sound_on.load(Ordering::Relaxed);
        if let Err(e) = self.config.save() {
            self.here.turns.note(&format!("Mute switches were not saved: {e:#}"));
        }
    }

    /// Why the models stopped talking, if they did since you last spoke.
    fn ended(&self) -> Option<String> {
        if self.here.turns.capped() {
            Some("Reply cap reached · your turn".into())
        } else {
            self.here.turns.handed_back().map(|who| format!("{} handed back to you", who.name()))
        }
    }

    pub fn status(&self) -> String {
        match self.here.turns.phase() {
            Phase::Thinking(who) => match self.here.turns.polled() {
                Some((done, all)) => format!("{} is voting… {done} of {all} votes are in", who.name()),
                None => format!("{} is thinking…", who.name()),
            },
            Phase::Speaking(who) => format!("{} is speaking · Esc cuts them off", who.name()),
            Phase::Idle if self.here.turns.seats().is_empty() => "Nobody at the table · add someone above".into(),
            Phase::Idle if !self.voiced_on() => self.ended().unwrap_or_else(|| "Type below".into()),
            Phase::Idle if !self.voices_ready => "Loading voices…".into(),
            Phase::Idle if !self.calling() && self.ended().is_some() => {
                format!("{} · not in a call, type below", self.ended().unwrap_or_default())
            }
            Phase::Idle if !self.calling() => match self.mic {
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
                    Mic::Hearing | Mic::Talking => "hearing you…",
                    Mic::Transcribing => "transcribing…",
                    Mic::Waiting if self.key_held() == Some(false) => "hold the talk key to speak",
                    Mic::Waiting => "listening",
                };
                format!("{turn} · {mic}")
            }
        }
    }

    /// The seat whose name the status begins with, if it does.
    pub fn status_about(&self) -> Option<Who> {
        let who = match self.here.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some(who),
            Phase::Idle => self.here.turns.handed_back(),
        }?;
        self.status().strip_prefix(who.name()).is_some_and(|rest| rest.starts_with(' ')).then_some(who)
    }

    /// Whether the microphone is listening right now.
    pub fn mic_open(&self) -> bool {
        self.mic_open.load(Ordering::Relaxed)
    }

    /// The loudness eased for drawing: rises at once, falls slowly. At the microphone while
    /// it listens, at the speaker while an assistant talks. `last` is what this returned a
    /// frame ago.
    pub fn meter(&self, last: f32) -> f32 {
        let call = self.call_key().and_then(|key| self.conversation(key));
        let speaking = call.is_some_and(|c| matches!(c.turns.phase(), Phase::Speaking(_)));
        let level = if self.mic_open() {
            // Full at eight times the level that counts as sound.
            let loudness = f32::from_bits(self.mic_level.load(Ordering::Relaxed));
            audio::reach(loudness, self.config.stt.threshold * 8.0)
        } else if speaking && self.sound() {
            let here = || f32::from_bits(self.out_level.load(Ordering::Relaxed));
            audio::reach(self.site.far().map_or_else(here, |far| far.loudness()), SPEAKER_FULL)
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
        let (tone, moving, height) = match self.here.turns.phase() {
            Phase::Speaking(who) if self.audible() => (seat(who), true, meter.max(0.15)),
            Phase::Speaking(who) | Phase::Thinking(who) => (seat(who), true, 0.05),
            Phase::Idle if !self.mic_open() || !self.calling() => {
                (if self.mic_on { Tone::Idle } else { Tone::Muted }, false, 0.0)
            }
            Phase::Idle => match self.mic {
                Mic::Hearing | Mic::Talking => (Tone::Voice, true, meter.max(0.15)),
                Mic::Transcribing => (Tone::Voice, true, 0.05),
                _ => (Tone::Idle, false, meter * 0.5),
            },
        };
        Activity { tone, moving, height }
    }
}

/// What `Engine::saved` compares: changes whenever a line is added, cut off written over, edited, reacted to or deleted, somebody comes
/// or goes, a connector is turned on or off, or a project is added or removed.
fn written(
    turns: &Turns,
    cast: &[Seat],
    on: &[String],
    projects: &[Project],
    (character, past): (bool, bool),
    (own, wordings, origin): Says,
) -> Written {
    let mut hash = DefaultHasher::new();
    turns.lines.last().map(|line| &line.text).hash(&mut hash);
    // A line further up was changed, or some were taken away.
    turns.edition.hash(&mut hash);
    turns.board.edition.hash(&mut hash);
    // What became of a proposal or a reminder, wherever it stands: one settled is not to come again.
    let settles = |line: &&turns::Line| matches!(line.speaker, Speaker::Remember { .. } | Speaker::Remind { .. });
    let proposed = turns.lines.iter().filter(settles);
    proposed.for_each(|line| format!("{:?}", line.speaker).hash(&mut hash));
    // An emoji put on a line or taken off it leaves `edition` as it is.
    let reacted = turns.lines.iter().enumerate().filter(|(_, line)| !line.reactions.is_empty());
    reacted.for_each(|(at, line)| (at, &line.reactions).hash(&mut hash));
    let last = hash.finish();
    let (seats, cast, on, projects) = (turns.seats().to_vec(), cast.to_vec(), on.to_vec(), projects.to_vec());
    let own = (character, turns.actions, past, own, wordings, origin);
    (turns.lines.len(), last, seats, cast, on, projects, own, turns.summary.clone())
}

/// The voice thread: synthesises one sentence at a time and plays it, so speech starts before
/// the whole reply is ready and can be dropped between sentences. When not `audible` (sound
/// muted, or no call) a reply counts as spoken at once. The volumes are the voices' and the app's sounds'.
fn speak(
    mut config: Config,
    jobs: Receiver<Voicing>,
    audible: &dyn Fn(Key, u64) -> bool,
    [volume, sound_volume]: [Arc<AtomicU32>; 2],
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
    let output = audio::Output::new(volume, level);
    // With a level of its own: its silence would hide how loud a voice is.
    let sounds = audio::Output::new(sound_volume, Arc::default());
    // The user was told that there is no speaker.
    let mut told = false;
    for job in jobs {
        match job {
            Voicing::Reload(new) => {
                // Turned off, the model goes; with nobody at the table it stays for who comes next.
                if new.kokoro != config.kokoro || !plugin::is_on(&new, "voice") {
                    engines = tts::Engines::default();
                }
                config = *new;
                voices = load(&mut engines, &config);
            }
            Voicing::Chime(audio, place) => {
                if let Ok(player) = speaker(&place, &sounds) {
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
                let problem = match (engines.voice(&config, &seat), speaker(&Place::Here, &output)) {
                    _ if stop() => None,
                    (Ok(mut voice), Ok(player)) => play(voice.as_mut(), player, &whole(text), &stop),
                    (Err(e), _) => Some(format!("{e:#}")),
                    (_, Err(e)) => Some(format!("no speaker ({e:#})")),
                };
                report(Event::Previewed { id, problem });
            }
            Voicing::Say { key, id, who, text, cancel, broken, call, place } => {
                let stop = || cancel.load(Ordering::Relaxed) || broken.load(Ordering::Relaxed) || !audible(key, call);
                let mut failure = None;
                if !stop() {
                    let voice =
                        voices.as_mut().map(|all| all.iter_mut().find(|(seat, _)| *seat == who).map(|(_, v)| v));
                    failure = match (voice, speaker(&place, &output)) {
                        (Ok(None), _) => Some("it has no voice loaded".to_string()),
                        (Ok(Some(voice)), Ok(player)) => {
                            told = false;
                            play(voice.as_mut(), player, &text, &stop)
                        }
                        (Err(e), _) => Some(format!("no voice ({e:#})")),
                        // The reply is there to read: it did not fail.
                        (_, Err(e)) => {
                            if !std::mem::replace(&mut told, true) {
                                report(Event::Soundless(format!("{e:#}")));
                            }
                            None
                        }
                    };
                }
                // If it was not all said, the whole reply may still be to come: that goes first.
                while text.recv().is_ok() {}
                if cancel.load(Ordering::Relaxed) {
                    continue;
                }
                report(match failure {
                    Some(why) => Event::VoiceFailed { key, id, why },
                    None => Event::Spoken { key, id },
                });
            }
        }
    }
}

/// What plays the sound of a call at this place, ready to.
fn speaker<'a>(place: &'a Place, here: &'a audio::Output) -> anyhow::Result<&'a dyn audio::Speaker> {
    match place {
        Place::Here => here.ready().map(|()| here as &dyn audio::Speaker),
        Place::Far(far) => Ok(far),
    }
}

/// A text that is all there, for `play`.
fn whole(text: String) -> Receiver<String> {
    let (send, said) = mpsc::channel();
    let _ = send.send(text);
    said
}

/// Speaks what comes through `text` until that is closed, and waits for it to finish playing, or
/// for `stop`. Returns why it could not.
fn play(
    voice: &mut dyn tts::Voice,
    player: &dyn audio::Speaker,
    text: &Receiver<String>,
    stop: &dyn Fn() -> bool,
) -> Option<String> {
    let mut failure = None;
    'text: while !stop() {
        let more = match text.recv_timeout(Duration::from_millis(20)) {
            Ok(more) => more,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        for sentence in tts::sentences(&more) {
            if stop() {
                break 'text;
            }
            match voice.say(&sentence) {
                Ok(audio) if !stop() => player.play(&audio),
                Ok(_) => {}
                Err(e) => {
                    failure = Some(format!("voice: {e:#}"));
                    break 'text;
                }
            }
        }
    }
    while !stop() && !player.idle() {
        std::thread::sleep(Duration::from_millis(20));
    }
    player.stop();
    failure
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::place::Out;
    use crate::scenario::Gender;
    use anyhow::{Result, bail};
    use std::ops::{Deref, DerefMut};

    /// A model that says who it is and how long it was given. With the model "slow" it thinks
    /// until it is cut off.
    struct Echo {
        seat: Seat,
        timeout: u64,
    }

    impl Backend for Echo {
        fn reply(&self, system: &str, prompt: &Prompt, cancel: &AtomicBool, _: &Uses) -> Result<Answer> {
            if self.seat.model == "slow" {
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                bail!("cut off");
            }
            if system == summary::SYSTEM {
                anyhow::ensure!(self.seat.model != "broken", "out of order");
                let so_far = prompt.text.split("\n").nth(1).unwrap_or_default();
                return Ok(Answer::text(format!("Summed up by {}: {so_far}", self.seat.name)));
            }
            let text = format!("{} here, {} seconds", self.seat.name, self.timeout);
            Ok(Answer::text(text))
        }
    }

    /// An engine on stubs in a folder of its own, which goes with it.
    struct Rig {
        engine: Engine,
        dir: PathBuf,
        /// What the voice thread would be sent, kept so that sending works.
        jobs: Receiver<Voicing>,
    }

    impl Deref for Rig {
        type Target = Engine;
        fn deref(&self) -> &Engine {
            &self.engine
        }
    }

    impl DerefMut for Rig {
        fn deref_mut(&mut self) -> &mut Engine {
            &mut self.engine
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            for key in self.engine.keys() {
                self.engine.focus(key);
                self.engine.cut();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const CONNECTORS: &str = r#"
        [chess]
        url = "http://localhost:9/mcp"
        tools = ["move"]
        [chess.claude]

        [casino]
        url = "http://localhost:9/mcp"
        tools = ["act"]
        default = false
        [casino.claude]
    "#;

    /// Claude, GPT and Grok in the settings, two connectors, and nobody in the conversation.
    fn rig() -> Rig {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("roundtable-engine-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("connectors.toml"), CONNECTORS).unwrap();
        let auto = config::Auto { when: config::Recast::Never, colour: false, ..config::Auto::default() };
        let config = Config { base: dir.clone(), name: "Ada".into(), auto, ..Config::default() };
        let (engine, jobs) = start(config);
        Rig { engine, dir, jobs }
    }

    fn start(config: Config) -> (Engine, Receiver<Voicing>) {
        start_woken(config, Arc::new(|| {}))
    }

    /// An engine whose seats answer what they are asked, for tests of what is around it.
    pub(crate) fn stubbed(config: Config, wake: Wake) -> Engine {
        start_woken(config, wake).0
    }

    fn start_woken(config: Config, wake: Wake) -> (Engine, Receiver<Voicing>) {
        let wires = Wires::new(&config);
        let (voicing, jobs) = mpsc::channel();
        // Listens to nothing until it is let go.
        let ears: Ears = Arc::new(|_, _, before| {
            let (changes, changed) = mpsc::channel();
            let thread = std::thread::spawn(move || {
                before.map(JoinHandle::join);
                while changed.recv().is_ok() {}
            });
            Listening { changes, thread }
        });
        let stub = |seat: &Seat, timeout| Arc::new(Echo { seat: seat.clone(), timeout }) as Arc<dyn Backend>;
        let sources = Agent::ALL.map(|_| Ok(Source::Stub(stub)));
        (Engine::wired(config, wake, wires, ears, voicing, sources), jobs)
    }

    impl Rig {
        fn add_all(&mut self, names: &[&str]) {
            names.iter().for_each(|name| self.add(name));
        }

        /// Take in events until nothing goes on in the conversation being worked on.
        fn settle(&mut self) {
            self.settle_until(|rig| rig.here.idle());
        }

        fn settle_until(&mut self, done: impl Fn(&Rig) -> bool) {
            let until = Instant::now() + Duration::from_secs(10);
            self.drain();
            while !done(self) {
                assert!(Instant::now() < until, "still going on");
                std::thread::sleep(Duration::from_millis(2));
                self.drain();
            }
        }

        fn seats(&self) -> Vec<&'static str> {
            self.here.turns.seats().iter().map(|who| who.name()).collect()
        }

        fn cast(&self) -> Vec<&str> {
            self.here.cast.iter().map(|seat| seat.name.as_str()).collect()
        }

        /// Who came and went, as the conversation's lines say.
        fn traffic(&self) -> Vec<String> {
            let line = |speaker| match speaker {
                Speaker::Joined(who) => Some(format!("+{}", who.name())),
                Speaker::Left(who) => Some(format!("-{}", who.name())),
                _ => None,
            };
            self.here.turns.lines.iter().filter_map(|l| line(l.speaker)).collect()
        }

        /// What the seats said.
        fn replies(&self) -> Vec<&str> {
            let said = self.here.turns.lines.iter().filter(|l| matches!(l.speaker, Speaker::Model(_)));
            said.map(|l| l.text.as_str()).collect()
        }

        /// A new conversation in the list. An id is the time it was made, in milliseconds.
        fn aside(&mut self) -> Key {
            std::thread::sleep(Duration::from_millis(3));
            self.open_aside(None)
        }
    }

    /// The reply `id` of a conversation, as its backend's thread reports it.
    fn reply(key: Key, id: u64, text: &str) -> Event {
        Event::Reply { key, id, result: Ok(Answer::text(text)), used: Vec::new() }
    }

    /// A rig with Claude in it, Grok to write summaries, and `n` messages.
    fn long(n: usize) -> Rig {
        let mut rig = rig();
        rig.add("Claude");
        more(&mut rig, n);
        rig
    }

    fn more(rig: &mut Rig, n: usize) {
        let from = rig.here.turns.lines.len();
        (from..from + n).for_each(|at| rig.here.turns.put_down(Deed::Said, &format!("message {at}."), Vec::new()));
    }

    fn summed_up(rig: &mut Rig) -> &summary::Summary {
        rig.settle_until(|rig| !rig.summing());
        &rig.here.turns.summary
    }

    #[test]
    fn a_summary_is_written_once_lines_fall_out_and_kept_in_the_file() {
        let mut rig = long(100);
        rig.set_summary(true, Some("Grok"));
        assert!(!rig.summing(), "all of it is still shown");
        assert_eq!(rig.summed_by().map(|seat| seat.name.as_str()), Some("Grok"));
        more(&mut rig, 150);
        let first = rig.here.turns.first();
        rig.say("@claude hello");
        rig.settle();
        let written = summed_up(&mut rig).clone();
        assert!(written.text.starts_with("Summed up by Grok"), "{}", written.text);
        assert!(written.covers >= first + 40, "{}", written.covers);
        // Nothing to do for the next few.
        rig.say("@claude and now?");
        rig.settle();
        assert!(!rig.summing() && rig.here.turns.summary == written);
        rig.keep();
        let id = rig.here.current.unwrap();
        assert_eq!(history::load(&rig.folder(), id).unwrap().summary, written);
        // One like it starts with none, written by the same.
        rig.new_like(id);
        assert_eq!(rig.here.turns.summary, written.afresh());
    }

    #[test]
    fn without_one_picked_a_seat_that_is_here_writes_the_summary() {
        let mut rig = long(250);
        rig.set_summary(true, None);
        assert!(summed_up(&mut rig).text.starts_with("Summed up by Claude"));
        rig.set_summary(false, None);
        assert!(!rig.here.turns.summary.text.is_empty(), "what is written stays");
        rig.config.seats.retain(|seat| seat.name != "Claude");
        rig.set_summary(true, Some("Nobody"));
        rig.write_summary();
        assert!(rig.here.unsummed.is_some(), "nobody is left to write it");
    }

    #[test]
    fn a_long_past_is_summed_up_a_stretch_at_a_time() {
        let mut rig = long(0);
        let long = "word ".repeat(300);
        (0..90).for_each(|_| rig.here.turns.put_down(Deed::Said, &long, Vec::new()));
        rig.set_summary(true, Some("Grok"));
        let first = rig.here.turns.first();
        let written = summed_up(&mut rig).clone();
        assert!(written.covers >= first && first > 40, "{} of {first}", written.covers);
        assert!(written.text.contains("Summed up by Grok: Summed up by Grok"), "the second had the first");
    }

    #[test]
    fn a_summary_is_written_again_when_a_message_in_it_changes() {
        let mut rig = long(250);
        rig.set_summary(true, Some("Grok"));
        summed_up(&mut rig);
        assert!(rig.edit_summary("what it said before", "Mine.").is_err());
        let mine = |rig: &mut Rig, text: &str| {
            let was = rig.here.turns.summary.text.clone();
            rig.edit_summary(&was, text).unwrap();
        };
        mine(&mut rig, "Mine.");
        assert!(rig.here.turns.summary.edited && !rig.summing());
        rig.amend(5, "something else").unwrap();
        assert!(rig.here.turns.summary.text.is_empty() && rig.summing(), "gone at once");
        let written = summed_up(&mut rig);
        assert!(written.text.starts_with("Summed up") && !written.edited);
        mine(&mut rig, "Mine.");
        rig.delete_line(5, false).unwrap();
        assert!(summed_up(&mut rig).text.starts_with("Summed up"));
        // Emptied, it is written anew.
        mine(&mut rig, " ");
        assert!(summed_up(&mut rig).text.starts_with("Summed up"));
    }

    #[test]
    fn what_an_abandoned_summary_says_is_dropped() {
        let mut rig = long(250);
        rig.config.seats.iter_mut().for_each(|seat| seat.model = "slow".into());
        rig.set_summary(true, Some("Grok"));
        let (key, old) = (rig.here.key, rig.here.summing.as_ref().unwrap().stop.clone());
        rig.delete_line(5, false).unwrap();
        assert!(old.load(Ordering::Relaxed) && rig.summing());
        rig.handle(Event::Summed { key, run: old, result: Ok("message 5".into()) });
        assert!(rig.here.turns.summary.text.is_empty() && rig.summing());
        // Neither is a conversation closed under it, and Cut off leaves it be.
        rig.cut();
        assert!(rig.summing());
        rig.open_aside(None);
        let other = rig.keys().into_iter().find(|one| *one != key).unwrap();
        rig.focus(other);
        rig.close_idle(&[other]);
        assert!(rig.keys().contains(&key));
        rig.focus(key);
        rig.set_summary(false, None);
        rig.focus(other);
        rig.close_idle(&[other]);
        assert!(!rig.keys().contains(&key));
    }

    #[test]
    fn a_summary_that_fails_is_not_asked_for_at_every_reply() {
        let mut rig = long(250);
        rig.config.seats.iter_mut().for_each(|seat| seat.model = "broken".into());
        rig.set_summary(true, Some("Grok"));
        summed_up(&mut rig);
        assert_eq!(rig.here.unsummed.as_ref().unwrap().0, "out of order");
        rig.say("@claude hello");
        rig.settle();
        assert!(!rig.summing());
        rig.config.seats.iter_mut().for_each(|seat| seat.model.clear());
        more(&mut rig, summary::RETRY);
        rig.say("@claude hello");
        rig.settle();
        assert!(!summed_up(&mut rig).text.is_empty() && rig.here.unsummed.is_none());
    }

    #[test]
    fn a_context_s_size_is_what_was_said_before_what_the_user_set() {
        use crate::turns::Held;
        let mut rig = rig();
        rig.add("Claude");
        let who = rig.here.cast[0].who();
        (rig.here.cast[0].model, rig.here.cast[0].context) = ("opus".into(), Some(500));
        let mut reply = |tokens, window| {
            rig.say("@claude hello");
            rig.settle();
            // The stub counts nothing: this is what a model would have said.
            let line = rig.here.turns.lines.iter_mut().rev().find(|l| matches!(l.speaker, Speaker::Model(_))).unwrap();
            line.held = Some(Held { tokens, window });
            (rig.held(), rig.capacity(&rig.here.cast[0]))
        };
        assert_eq!(reply(100, None), (vec![(who, Held { tokens: 100, window: Some(500) })], None));
        assert_eq!(reply(120, Some(900)), (vec![(who, Held { tokens: 120, window: Some(900) })], Some(900)));
        // A later reply that did not say has the size the same model said before.
        assert_eq!(reply(130, None), (vec![(who, Held { tokens: 130, window: Some(900) })], Some(900)));
        // Another model is not known by it.
        let other = Seat { model: "haiku".into(), ..rig.here.cast[0].clone() };
        assert_eq!(rig.capacity(&other), None);
    }

    #[test]
    fn a_cli_s_default_is_named_once_it_is_known() {
        use crate::turns::Held;
        let mut rig = rig();
        rig.add("GPT");
        let seat = rig.here.cast[0].clone();
        rig.say("hello");
        rig.settle();
        // From before the CLI had said which it is.
        let line = rig.here.turns.lines.iter_mut().rev().find(|l| matches!(l.speaker, Speaker::Model(_))).unwrap();
        assert_eq!(line.by, "GPT");
        line.held = Some(Held { tokens: 100, window: Some(900) });
        rig.sources[Agent::Gpt as usize] = Ok(Source::Cli(Box::new(Cli::defaulting("gpt-of-tests"))));
        assert_eq!(rig.played_by(&seat), "GPT · gpt-of-tests");
        assert_eq!(rig.capacity(&seat), Some(900), "what an older line said still counts");
        let picked = Seat { model: "gpt-picked".into(), ..seat };
        assert_eq!(rig.played_by(&picked), "GPT · gpt-picked");
        assert_eq!(rig.capacity(&picked), None);
    }

    #[test]
    fn a_reply_keeps_the_model_that_wrote_it() {
        let mut rig = rig();
        rig.add("Claude");
        for model in ["opus", "haiku"] {
            rig.here.cast[0].model = model.into();
            rig.reseat(&[]);
            rig.say("hello");
            rig.settle();
        }
        let lines = rig.here.turns.lines.iter();
        let by: Vec<_> = lines.filter(|l| matches!(l.speaker, Speaker::Model(_))).map(|l| l.by.as_str()).collect();
        assert_eq!(by, ["Claude · opus", "Claude · haiku"]);
        assert!(rig.here.turns.lines.iter().all(|l| l.speaker != Speaker::Human || l.by.is_empty()));
    }

    #[test]
    fn a_seat_added_is_a_copy_of_the_settings_seat() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT", "Claude", "Nobody"]);
        assert_eq!(rig.seats(), ["Claude", "GPT", "Claude 2"]);
        assert_eq!(rig.cast(), ["Claude", "GPT", "Claude 2"]);
        assert!(rig.here.turns.lines.is_empty(), "before anything is said nobody is told");
        rig.config.seats[0].model = "changed".into();
        assert_ne!(rig.seat_of(Who::new("Claude")).unwrap().model, "changed");
        // One hidden in the settings is not offered, and a full table takes nobody.
        rig.config.seats[2].enabled = false;
        rig.add("Grok");
        assert_eq!(rig.seats().len(), 3);
        rig.config.max_seats = 3;
        rig.add("GPT");
        assert_eq!(rig.seats().len(), 3);
    }

    #[test]
    fn the_user_may_play_a_character_of_a_scenario() {
        let mut rig = rig();
        let scene = crate::scenario::Scenario {
            title: "Keep".into(),
            shared: "Cy guards Bo.".into(),
            characters: vec![("Cy".into(), "CYSECRET".into()), ("Bo".into(), "You are Bo.".into())],
            ..Default::default()
        };
        rig.scenario(&scene, &["".into(), "Claude".into()], &[], Some(0), &[]);
        assert_eq!(rig.here.turns.seats(), [Who::new("Bo")]);
        let me = rig.here.turns.me().to_owned();
        assert!(rig.here.turns.brief().contains(&format!("{me} plays Cy in this scene")));
        let note = rig.here.turns.lines.last().unwrap();
        assert!(note.speaker == Speaker::Note && note.text.contains("CYSECRET"), "{note:?}");
        assert!(!rig.here.turns.prompt(Who::new("Bo")).contains("CYSECRET"));
        rig.scenario(&scene, &["Claude".into(), "Claude".into()], &[], None, &[]);
        assert_eq!(rig.here.turns.seats().len(), 2);
        assert_eq!(rig.here.turns.brief(), "Cy guards Bo.");
        assert!(!rig.here.turns.actions);
        let acted = crate::scenario::Scenario { actions: true, ..scene.clone() };
        rig.scenario(&acted, &["Claude".into(), "Claude".into()], &[], None, &[]);
        let id = rig.here.current.unwrap();
        assert!(rig.here.turns.actions && history::load(&rig.folder(), id).unwrap().actions);
        // Its name may be the user's own, which no seat may have.
        let named = scene.renamed(&[me], &[]).unwrap();
        rig.scenario(&named, &["".into(), "Claude".into()], &[], Some(0), &[]);
        assert_eq!(rig.here.turns.seats(), [Who::new("Bo")]);
    }

    #[test]
    fn a_conversation_remembers_its_scenario_and_reads_its_texts_again() {
        let mut rig = rig();
        let mut scene = crate::scenario::Scenario {
            title: "Keep".into(),
            shared: "Cy guards Bo.".into(),
            characters: vec![("Cy".into(), "You are Cy.".into()), ("Bo".into(), "You are Bo.".into())],
            ..Default::default()
        };
        rig.scenario(&scene, &["Claude".into(), "Claude".into()], &[], None, &[]);
        assert!(rig.scenario_texts(&scene).is_err(), "it is not said yet where it came from");
        assert!(rig.tie_scenario("Keep", &scene));
        let mut cast = rig.here.cast.clone();
        cast[0].name = "Max".into();
        rig.edit(cast);
        rig.keep();
        let id = rig.here.current.unwrap();
        let kept = history::load(&rig.folder(), id).unwrap().origin.unwrap();
        assert_eq!((kept.id.as_str(), kept.parts[0].file.as_str(), kept.parts[0].name.as_str()), ("Keep", "Cy", "Max"));
        // Nothing is changed by looking.
        scene.characters[0].1 = "You are Cy, and tired.".into();
        let texts = rig.scenario_texts(&scene).unwrap();
        assert_eq!(texts.seats[0].as_ref().unwrap().1, "You are Max, and tired.");
        assert_eq!((texts.brief.as_str(), rig.here.cast[0].instructions.as_str()), ("Max guards Bo.", "You are Cy."));
        rig.new_like(id);
        assert_eq!(rig.here.origin.as_ref(), Some(&kept), "a new one like it came from there too");
        rig.new_conversation();
        assert!(rig.here.origin.is_none() && !rig.tie_scenario("Keep", &scene) && rig.here.origin.is_none());
    }

    #[test]
    fn a_scenario_starts_with_characters_left_out_and_added() {
        let mut rig = rig();
        let scene = crate::scenario::Scenario {
            title: "Keep".into(),
            shared: "Cy guards Bo and Di.".into(),
            characters: ["Cy", "Bo", "Di"].map(|name| (name.into(), format!("{name} SECRET"))).into(),
            genders: vec![Gender::Man; 3],
            ..Default::default()
        };
        let eve = crate::scenario::Added {
            name: "Eve".into(),
            gender: Gender::Woman,
            text: "You are new.".into(),
            known: "the cook".into(),
            groups: vec!["Staff".into()],
        };
        let scene = scene.with(&[eve]).unwrap();
        let agents = ["Claude", "", "GPT", "Grok"].map(String::from);
        // Two seats are enough: neither the one left out nor the user's own takes one.
        rig.config.max_seats = 2;
        rig.scenario(&scene, &agents, &[], Some(0), &[1]);
        assert_eq!(rig.seats(), ["Di", "Eve"]);
        let cast: Vec<_> = rig.here.cast.iter().map(|seat| (seat.agent, seat.instructions.as_str())).collect();
        assert_eq!(cast, [(config::Agent::Gpt, "Di SECRET"), (config::Agent::Grok, "You are new.")]);
        let brief = rig.here.turns.brief();
        assert!(brief.contains("Bo is not in this scene") && !brief.contains("Bo is a man"), "{brief}");
        assert!(brief.contains("Di is a man. Eve is a woman.") && brief.contains("plays Cy in this scene"), "{brief}");
        assert!(!rig.here.turns.prompt(Who::new("Di")).contains("Bo SECRET"));
        assert!(
            brief.contains("What everyone knows about Eve: the cook.") && !brief.contains("You are new"),
            "{brief}"
        );
        assert_eq!(rig.here.cast[1].groups, ["Staff"]);
        // Everyone is told of her when the user plays her too.
        rig.scenario(&scene, &agents, &[], Some(3), &[1]);
        let brief = rig.here.turns.brief();
        assert!(brief.contains("Eve is in this scene too") && brief.contains("plays Eve in this scene"), "{brief}");
        assert!(!rig.here.turns.prompt(Who::new("Di")).contains("You are new"));
        // One left out is nobody's, the user's neither; with nobody left nothing starts.
        rig.scenario(&scene, &agents, &[], Some(1), &[0, 1]);
        assert!(!rig.here.turns.brief().contains(" plays Bo in"));
        let before = rig.here.current;
        rig.scenario(&scene, &agents, &[], Some(0), &[1, 2, 3]);
        assert_eq!((rig.here.current, rig.seats().len()), (before, 2));
        assert!(rig.here.turns.lines.last().unwrap().text.contains("nobody left"));
    }

    #[test]
    fn a_conversation_keeps_whether_its_characters_show_actions() {
        let mut rig = rig();
        rig.add_all(&["Claude"]);
        let draft = rig.here.cast[0].clone();
        rig.set_actions(true);
        assert!(!rig.here.turns.actions, "only in character mode");
        rig.set_character(true);
        rig.say("@claude hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        // Changed with nothing new said, it is written all the same.
        rig.set_actions(true);
        assert!(prompt::written(&rig.told(0, &draft).unwrap()).contains("Actions: you may"));
        rig.keep();
        assert!(history::load(&rig.folder(), id).unwrap().actions);
        rig.new_like(id);
        assert!(rig.here.turns.actions);
        rig.new_conversation();
        assert!(!rig.here.turns.actions);
        rig.load(id);
        assert!(rig.here.turns.actions);
        rig.set_character(false);
        assert!(!rig.here.turns.actions);
    }

    #[test]
    fn a_character_speaks_with_a_voice_of_its_gender() {
        let mut rig = rig();
        let voices = rig.config.path(&rig.config.kokoro.voices);
        std::fs::create_dir_all(&voices).unwrap();
        for voice in ["af_heart", "bf_emma", "am_adam", "bm_lewis"] {
            std::fs::write(voices.join(format!("{voice}.bin")), "").unwrap();
        }
        rig.config.auto.excluded.clear();
        rig.config.seats[0].voice = "af_heart".into();
        let mut scene = crate::scenario::Scenario {
            title: "Keep".into(),
            characters: ["Cy", "Bo", "Di"].map(|name| (name.into(), String::new())).into(),
            genders: vec![Gender::Man, Gender::Woman, Gender::Man],
            ..Default::default()
        };
        let agents = vec!["Claude".to_string(); 3];
        rig.scenario(&scene, &agents, &[], None, &[]);
        let voices: Vec<String> = rig.here.cast.iter().map(|seat| seat.voice.clone()).collect();
        assert!(Gender::Man.fits(&voices[0]) && Gender::Man.fits(&voices[2]) && voices[0] != voices[2], "{voices:?}");
        assert_eq!(voices[1], "af_heart", "the agent's own voice fits");
        assert!(rig.here.turns.brief().contains("Cy is a man. Bo is a woman. Di is a man."));
        // Not said, it is the agent's own, and the seats are told nothing.
        scene.genders.clear();
        rig.scenario(&scene, &agents, &[], None, &[]);
        assert_eq!(rig.here.cast[0].voice, "af_heart");
        assert!(!rig.here.turns.brief().contains("is a "));
    }

    #[test]
    fn a_conversations_wording_comes_before_the_settings_and_stays_with_it() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        let links = |rig: &Rig| {
            let told = rig.told(0, &rig.here.cast[0]).unwrap();
            told.into_iter().find(|block| block.key == "links").unwrap().text
        };
        let app = links(&rig);
        let prompt = [("links".to_string(), "No links.".to_string()), ("nothing".into(), "x".into())].into();
        let config = Config { prompt, ..rig.config.clone() };
        rig.apply(config);
        assert_eq!((links(&rig).as_str(), rig.config.prompt.len()), ("No links.", 1));
        rig.set_wording("nothing", Some(None));
        assert!(rig.here.wordings.is_empty());
        rig.set_wording("links", Some(None));
        assert_eq!(links(&rig), app);
        rig.set_wording("links", Some(Some("Links are fine, {me}.".into())));
        rig.say("hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        std::thread::sleep(Duration::from_millis(3));
        rig.new_like(id);
        assert_eq!(links(&rig), "Links are fine, Claude.", "a copy is worded as the first");
        rig.open(id);
        assert_eq!(links(&rig), "Links are fine, Claude.");
        rig.set_wording("links", None);
        assert_eq!(links(&rig), "No links.");
    }

    /// A rig with memories on, and Claude in the conversation.
    fn remembering() -> Rig {
        let mut rig = rig();
        let mut config = rig.config.clone();
        config.plugins.insert(plugin::memories::ID.into(), true);
        rig.apply(config);
        rig.new_listed();
        rig.add("Claude");
        rig
    }

    /// What the seat at this place in the cast is told of memories, and which it may search.
    fn recalled(rig: &Rig, place: usize) -> (String, Option<String>) {
        let told = rig.told(place, &rig.here.cast[place]).unwrap();
        let told = told.into_iter().filter(|block| block.source == "memories").map(|block| block.text);
        let known = rig.tables().known(&rig.here.cast[place]);
        (told.collect::<Vec<_>>().join("\n"), known.map(|known| known.search("").unwrap()))
    }

    #[test]
    fn the_board_is_kept_with_its_conversation_and_follows_the_switches() {
        let mut rig = rig();
        let mut config = rig.config.clone();
        config.plugins.insert(plugin::board::ID.into(), true);
        rig.apply(config.clone());
        rig.new_listed();
        rig.add("Claude");
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.edit_board("", "## Plan\n- train").unwrap();
        assert!(rig.here.saved != rig.written(), "an edit is something to save");
        rig.keep();
        assert_eq!(history::load(&rig.folder(), id).unwrap().board.text, "## Plan\n- train");
        let told = |rig: &Rig| {
            let told = rig.told(0, &rig.here.cast[0]).unwrap();
            (
                told.iter().any(|block| block.source == "board"),
                rig.here.turns.prompt(Who::new("Claude")).contains("- train"),
            )
        };
        assert_eq!(told(&rig), (true, true));
        rig.set_board(false);
        assert_eq!(told(&rig), (false, false));
        rig.set_board(true);
        config.plugins.insert(plugin::board::ID.into(), false);
        rig.apply(config);
        assert_eq!((told(&rig), rig.here.turns.board.text.is_empty()), ((false, false), false));
        // A new conversation with the same seats begins with an empty one.
        rig.new_like(id);
        assert!(rig.here.turns.board.is_empty());
        rig.open(id);
        assert_eq!(rig.here.turns.board.text, "## Plan\n- train");
    }

    /// A rig with the web on, and two seats in the conversation, of which Claude is at a reply that takes a while.
    fn surfing(change: impl Fn(&mut Config)) -> Rig {
        let mut rig = rig();
        let mut config = rig.config.clone();
        config.plugins.insert(plugin::web::ID.into(), true);
        change(&mut config);
        rig.apply(config);
        rig.new_listed();
        rig.add("Claude");
        rig.add("GPT");
        rig.here.turns.typed("hello");
        assert_eq!(rig.here.turns.phase(), Phase::Thinking(Who::new("Claude")));
        rig
    }

    /// A seat asks to open a page of a site: what it is told.
    fn wants(rig: &mut Rig, seat: &str, site: &str) -> Receiver<bool> {
        let (answer, said) = mpsc::channel();
        let (key, seat, url) = (rig.here.key, seat.to_string(), format!("https://{site}/"));
        rig.handle(Event::Site { key, seat, site: site.into(), url, answer });
        said
    }

    #[test]
    fn a_site_is_opened_only_once_you_allow_it() {
        let mut rig = surfing(|_| {});
        let said = wants(&mut rig, "Claude", "a.no");
        assert_eq!((said.try_recv().ok(), rig.here.asks.len()), (None, 1));
        let id = rig.here.asks[0].id;
        rig.answer_site(id + 1, web::Choice::Now);
        assert!(said.try_recv().is_err(), "a click on another card does nothing");
        // Two pages of the site are one question, answered together.
        let again = wants(&mut rig, "Claude", "a.no");
        rig.answer_site(id, web::Choice::Now);
        assert_eq!((said.recv(), again.recv(), rig.here.asks.len()), (Ok(true), Ok(true), 0));
        assert_eq!(wants(&mut rig, "Claude", "a.no").recv(), Ok(true), "it is not asked again");
        assert!(rig.config.web.sites.is_empty());

        let said = wants(&mut rig, "Claude", "b.no");
        let id = rig.here.asks[0].id;
        rig.answer_site(id, web::Choice::No);
        assert_eq!(said.recv(), Ok(false));
        assert_eq!(wants(&mut rig, "Claude", "b.no").recv(), Ok(false), "nor when you said no in this turn");

        let said = wants(&mut rig, "Claude", "c.no");
        let id = rig.here.asks[0].id;
        rig.answer_site(id, web::Choice::Always);
        assert_eq!((said.recv(), &rig.config.web.sites[..]), (Ok(true), &["c.no".to_string()][..]));
        assert!(std::fs::read_to_string(rig.dir.join("roundtable.toml")).unwrap().contains("c.no"));

        // What was allowed here is this conversation's alone; what always is, is not.
        rig.new_listed();
        rig.add("Claude");
        rig.here.turns.typed("hello");
        assert_eq!(wants(&mut rig, "Claude", "c.no").recv(), Ok(true));
        assert!(wants(&mut rig, "Claude", "a.no").try_recv().is_err());
    }

    #[test]
    fn a_reminder_goes_off_also_in_a_conversation_that_is_closed() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        assert!(rig.command(&[], "/remind 20m tea", false).unwrap_err().to_string().contains("Plugins"));
        let mut config = rig.config.clone();
        config.plugins.insert(plugin::reminders::ID.into(), true);
        rig.apply(config);
        assert!(rig.command(&[], "/remind tea", false).is_err() && rig.command(&[], "/remind 20m", false).is_err());
        rig.command(&[], "/remind 20m tea", false).unwrap();
        let line = rig.here.turns.lines.last_mut().unwrap();
        let Speaker::Remind { due, .. } = &mut line.speaker else { panic!("{line:?}") };
        assert!(*due > history::now() + 19 * 60_000);
        let later = *due;
        rig.keep();
        let id = rig.here.current.unwrap();
        assert_eq!(rig.history.iter().find(|s| s.id == id).unwrap().due, Some(later));

        // Cancelled, it is so in the file as well.
        let at = rig.here.turns.lines.len() - 1;
        rig.drop_reminder(at).unwrap();
        rig.keep();
        assert_eq!(rig.history.iter().find(|s| s.id == id).unwrap().due, None);
        rig.command(&[], "/remind 20m tea", false).unwrap();

        // Another is on screen as the time comes.
        let Speaker::Remind { due, .. } = &mut rig.here.turns.lines.last_mut().unwrap().speaker else { panic!() };
        *due = 1_000;
        rig.keep();
        rig.new_listed();
        let shown = rig.here.key;
        rig.parked.clear();
        rig.last_rung = Instant::now() - Duration::from_secs(1);
        rig.tick(&[shown]);
        assert_eq!(rig.here.key, shown);
        let open = rig.parked.iter().find(|c| c.current == Some(id)).expect("it is opened");
        assert!(open.turns.lines.iter().any(|line| matches!(line.speaker, Speaker::Due { due: 1_000, .. })));
        assert_eq!(open.turns.phase(), Phase::Thinking(Who::new("Claude")));

        // Not in a story.
        rig.add("GPT");
        rig.set_character(true);
        assert!(rig.command(&[], "/remind 20m tea", false).is_err());
    }

    #[test]
    fn a_seats_dice_are_rolled_by_the_app_and_seen_by_everyone() {
        let mut rig = surfing(|config| {
            config.plugins.insert(plugin::web::ID.into(), false);
            config.plugins.insert(plugin::dice::ID.into(), true);
        });
        assert!(rig.here.seated.iter().all(|seat| seat.open.dice && seat.open.web.is_none()));
        let ask = |rig: &mut Rig, place: usize, arguments: serde_json::Value| {
            let roller = rig.tables().roller(&rig.here.cast[place]).unwrap();
            let asking = std::thread::spawn(move || roller.call(plugin::dice::ROLL, &arguments));
            while !asking.is_finished() {
                rig.tick(&[]);
                std::thread::sleep(Duration::from_millis(5));
            }
            asking.join().unwrap()
        };
        let said = ask(&mut rig, 0, serde_json::json!({ "dice": "2d6", "for": "the\nlock" })).unwrap();
        let line = rig.here.turns.lines.last().unwrap();
        assert_eq!(line.speaker, Speaker::Roll { by: Who::new("Claude"), private: false });
        assert!(line.text.starts_with("rolls 2d6 for the lock: ") && said == format!("Claude {}", line.text), "{said}");
        assert!(rig.here.turns.transcript().contains(&format!("({said})")));
        assert!(ask(&mut rig, 0, serde_json::json!({ "dice": "a coin" })).unwrap_err().to_string().contains("2d6"));
        assert!(ask(&mut rig, 1, serde_json::json!({ "dice": "d6" })).is_err(), "it is not its turn");
        for _ in 0..9 {
            ask(&mut rig, 0, serde_json::json!({ "dice": "d6" })).unwrap();
        }
        assert!(ask(&mut rig, 0, serde_json::json!({ "dice": "d6" })).is_err(), "enough for one reply");
        // The web is not open for that.
        let asker = rig.tables().roller(&rig.here.cast[0]).unwrap();
        let asking = std::thread::spawn(move || asker.call("search", &serde_json::json!({ "query": "x" })));
        while !asking.is_finished() {
            rig.tick(&[]);
        }
        assert!(asking.join().unwrap().is_err());
    }

    #[test]
    fn a_seat_whose_turn_is_over_waits_for_no_site() {
        let mut rig = surfing(|_| {});
        assert!(wants(&mut rig, "GPT", "a.no").recv().is_err(), "it is not its turn");
        let said = wants(&mut rig, "Claude", "a.no");
        rig.cut();
        rig.tick(&[]);
        assert!(said.recv().is_err() && rig.here.asks.is_empty());
    }

    #[test]
    fn with_asking_off_every_site_is_open_but_where_the_web_is_off() {
        let mut rig = surfing(|config| config.web.ask = false);
        assert_eq!(wants(&mut rig, "Claude", "a.no").recv(), Ok(true));
        let told = |rig: &Rig| {
            let told = rig.told(0, &rig.here.cast[0]).unwrap();
            (rig.here.seated[0].open.web, told.iter().filter(|block| block.source == "web").count())
        };
        assert_eq!(told(&rig), (Some(false), 1));
        rig.set_web(false);
        assert_eq!(wants(&mut rig, "Claude", "a.no").recv(), Ok(false));
        assert_eq!(told(&rig), (None, 0));
        rig.set_web(true);
        let mut config = rig.config.clone();
        config.web.search = "http://127.0.0.1:9".into();
        rig.apply(config.clone());
        assert_eq!(told(&rig), (Some(true), 2));
        config.plugins.insert(plugin::web::ID.into(), false);
        rig.apply(config);
        assert_eq!((told(&rig), rig.desk.is_none()), ((None, 0), true));
    }

    #[test]
    fn what_a_seats_tool_leaves_is_done_by_the_app_and_answered() {
        let mut rig = surfing(|config| config.web.ask = false);
        let ask = |rig: &mut Rig, place: usize| {
            let asker = rig.tables().asker(&rig.here.cast[place]).unwrap();
            // Refused by the app itself: nothing is sent anywhere.
            let arguments = serde_json::json!({ "url": "http://127.0.0.1:9/" });
            let asked = std::thread::spawn(move || asker.call("fetch", &arguments));
            while !asked.is_finished() {
                rig.tick(&[]);
                std::thread::sleep(Duration::from_millis(5));
            }
            asked.join().unwrap().unwrap_err().to_string()
        };
        assert!(ask(&mut rig, 0).contains("this computer"));
        assert!(ask(&mut rig, 1).contains("not open to you"), "only the seat whose turn it is");
    }

    #[test]
    fn a_private_memory_goes_with_its_agent_whatever_it_is_called() {
        let mut rig = remembering();
        rig.add("Claude");
        rig.add("GPT");
        let ids: Vec<String> = rig.here.cast.iter().map(|seat| seat.id.clone()).collect();
        assert!(!ids[0].is_empty() && ids[0] == ids[1] && ids[0] != ids[2]);
        rig.remember("Ada owns a boat.", Some(Who::new("Claude 2")), true, "Ada").unwrap();
        rig.remember("Ada sings.", None, true, "Ada").unwrap();
        for (place, boat) in [(0, true), (1, true), (2, false)] {
            let (told, found) = recalled(&rig, place);
            assert_eq!((told.contains("boat"), found.unwrap().contains("boat")), (boat, boat));
            assert!(told.contains("Ada sings."));
        }
        // The page cannot give a seat another's.
        let mut cast = rig.here.cast.clone();
        cast[2].id = ids[0].clone();
        cast[0].id.clear();
        rig.edit(cast);
        assert_eq!(rig.here.cast.iter().map(|seat| seat.id.clone()).collect::<Vec<_>>(), ids);

        // Renamed in the settings, by a page that read them before it had an id: the same agent.
        let mut config = rig.config.clone();
        config.seats[0].id.clear();
        rig.apply(config);
        assert_eq!(rig.config.seats[0].id, ids[0]);
        let mut config = rig.config.clone();
        config.seats[0].name = "Clo".into();
        // A copy of it is another.
        config.seats.push(Seat { name: "Copy".into(), ..config.seats[0].clone() });
        rig.apply(config);
        rig.new_listed();
        rig.new_conversation();
        rig.add_all(&["Clo", "Copy"]);
        assert!(recalled(&rig, 0).0.contains("boat") && !recalled(&rig, 1).0.contains("boat"));
        assert_eq!(
            Config::parse(&std::fs::read_to_string(rig.dir.join("roundtable.toml")).unwrap()).unwrap().seats[0].id,
            ids[0]
        );
        // One from before there were ids gets the shared ones alone, and can have none of its own.
        rig.here.cast[0].id.clear();
        let (told, found) = recalled(&rig, 0);
        assert!(told.contains("sings") && !told.contains("boat") && !found.unwrap().contains("boat"));
        assert!(rig.remember("Ada skis.", Some(Who::new("Clo")), true, "Ada").is_err());
    }

    #[test]
    fn nothing_is_remembered_where_it_is_turned_off() {
        let mut rig = remembering();
        rig.remember("Ada sings.", None, true, "Ada").unwrap();
        let on = |rig: &Rig| {
            let (told, found) = recalled(rig, 0);
            let reach = rig.here.seated[0].open.memories.is_some();
            assert!(
                [told.contains("sings"), told.contains("<remember>"), found.is_some()].iter().all(|it| *it == reach)
            );
            reach
        };
        assert!(on(&rig));
        rig.set_character(true);
        assert!(!on(&rig) && rig.remember("Ada skis.", None, true, "Ada").is_err());
        rig.set_character(false);
        rig.set_memories(false);
        assert!(!on(&rig));
        rig.say("hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        std::thread::sleep(Duration::from_millis(3));
        rig.new_like(id);
        assert!(!on(&rig), "a copy is as the first was");
        rig.open(id);
        assert!(!on(&rig));
        rig.set_memories(true);
        assert!(on(&rig));
        let mut config = rig.config.clone();
        config.plugins.insert(plugin::memories::ID.into(), false);
        rig.apply(config);
        assert!(!on(&rig));
        assert_eq!(memories::all(&rig.dir).unwrap().len(), 1, "nothing is deleted");
    }

    #[test]
    fn a_proposed_memory_is_kept_only_when_the_user_says_so() {
        let mut rig = remembering();
        rig.add("GPT");
        let propose = |rig: &mut Rig, text: &str| {
            let known = rig.tables().known(&rig.here.cast[0]).map(|known| known.keys());
            rig.here.turns.known = known;
            rig.here.turns.heard("Claude, hi");
            let id = (0..99).find(|id| rig.here.turns.asked(*id).is_some()).unwrap();
            rig.here.turns.replied(id, &format!("<remember>{text}</remember>"));
            rig.here.turns.lines.len() - 1
        };
        let at = propose(&mut rig, "Ada owns a boat");
        assert!(rig.here.turns.proposed(at).is_some());
        assert!(memories::all(&rig.dir).unwrap().is_empty(), "not before Keep");
        assert!((0..2).all(|place| !recalled(&rig, place).0.contains("boat")));
        assert!(rig.keep_memory(at, " ", false, true).is_err() && rig.here.turns.proposed(at).is_some());
        rig.keep();
        rig.keep_memory(at, "Ada owns two boats", false, true).unwrap();
        assert!(rig.keep_memory(at, "Ada owns three", false, true).is_err(), "once");
        assert!(recalled(&rig, 0).0.contains("two boats") && !recalled(&rig, 1).0.contains("boat"));
        let kept = &memories::all(&rig.dir).unwrap()[0];
        assert_eq!((kept.by.as_str(), kept.conversation), ("Claude", rig.here.current));
        // It is settled in the file too.
        rig.keep();
        let loaded = history::load(&rig.folder(), rig.here.current.unwrap()).unwrap();
        assert!(matches!(loaded.lines[at].speaker, Speaker::Remember { fate: turns::Fate::Kept, .. }));
        let lines = rig.here.turns.lines.len();
        propose(&mut rig, "ada owns two boats.");
        assert_eq!(rig.here.turns.lines.len(), lines + 1, "only what the user said");
        let at = propose(&mut rig, "Ada skis");
        rig.drop_memory(at);
        assert_eq!(memories::all(&rig.dir).unwrap().len(), 1);
        // One who left may still have a proposal waiting, to keep as its own.
        rig.leave("GPT");
        let seats = rig.reached().1;
        assert!(seats.iter().any(|(name, same, _)| *name == "GPT" && same == &["GPT"]), "{seats:?}");
    }

    /// The conversation a seat's look at the others leaves out, or None where it may not look.
    fn left_out(rig: &Rig) -> Option<Option<u64>> {
        let told = prompt::written(&rig.told(0, &rig.here.cast[0]).unwrap()).contains("earlier conversations");
        assert_eq!(told, rig.here.seated[0].open.past, "it is told what it has");
        rig.tables().past.map(|past| past.current)
    }

    #[test]
    fn seats_look_at_other_conversations_only_where_it_is_turned_on() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        assert_eq!(left_out(&rig), None, "off as shipped");
        // The default is for new ones alone.
        let config = Config { past_conversations: true, ..rig.config.clone() };
        rig.apply(config);
        assert_eq!(left_out(&rig), None);
        let (first, first_key) = (rig.here.current.unwrap(), rig.here.key);
        rig.set_past(true);
        assert_eq!(left_out(&rig), Some(Some(first)));
        rig.set_past(false);
        rig.say("hello");
        rig.settle();
        rig.keep();

        let second = rig.aside();
        rig.focus(second);
        rig.add("Claude");
        let id = rig.here.current.unwrap();
        assert_eq!(left_out(&rig), Some(Some(id)));
        // Characters do not look outside their story.
        rig.set_character(true);
        assert_eq!(left_out(&rig), None);
        rig.set_character(false);
        assert_eq!(left_out(&rig), Some(Some(id)));
        rig.say("hello");
        rig.settle();
        rig.keep();

        // A later default changes neither, nor does opening them again; a copy is as the first was.
        let config = Config { past_conversations: false, ..rig.config.clone() };
        rig.apply(config);
        assert_eq!(left_out(&rig), Some(Some(id)));
        assert!(history::load(&rig.folder(), id).unwrap().past && !history::load(&rig.folder(), first).unwrap().past);
        std::thread::sleep(Duration::from_millis(3));
        rig.new_like(id);
        let copy = rig.here.current.unwrap();
        assert!(copy != id);
        assert_eq!(left_out(&rig), Some(Some(copy)));
        rig.focus(first_key);
        assert_eq!(left_out(&rig), None);
    }

    #[test]
    fn a_conversation_without_a_file_gets_one_before_its_seats_look_at_the_others() {
        let mut rig = rig();
        rig.add("Claude");
        rig.set_past(true);
        assert_eq!((rig.here.current, left_out(&rig)), (None, Some(None)));
        rig.say("hello");
        assert!(rig.here.current.is_some(), "before the reply is in");
        assert_eq!(left_out(&rig), Some(rig.here.current));
        rig.settle();
        // Opened again from its file.
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.new_listed();
        let key = rig.here.key;
        let parked: Vec<Key> = rig.keys().into_iter().filter(|other| *other != key).collect();
        rig.parked.retain(|c| !parked.contains(&c.key));
        rig.open(id);
        assert_eq!(left_out(&rig), Some(Some(id)));
    }

    #[test]
    fn conversations_made_at_once_have_files_of_their_own() {
        let mut rig = rig();
        for _ in 0..20 {
            rig.new_listed();
            rig.say("hello");
        }
        let ids: HashSet<u64> = rig.history.iter().map(|kept| kept.id).collect();
        assert_eq!((ids.len(), rig.history.len()), (20, 20));
        assert_eq!(history::list(&rig.folder()).len(), 20);
    }

    #[test]
    fn a_conversation_kept_from_the_others_stays_so() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        rig.say("hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.withhold(id, true);
        let withheld = |rig: &Rig| (rig.history[0].withheld, history::list(&rig.folder())[0].withheld);
        assert_eq!(withheld(&rig), (true, true));
        rig.say("more");
        rig.settle();
        rig.keep();
        assert_eq!(withheld(&rig), (true, true), "also once it is written again");
        rig.withhold(id, false);
        assert_eq!(withheld(&rig), (false, false));
    }

    #[test]
    fn a_pinned_conversation_stays_pinned_and_in_its_folder() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        rig.say("hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.file_under(id, "Work");
        rig.pin(id, true);
        rig.say("more");
        rig.settle();
        rig.keep();
        let marks = |rig: &Rig| {
            let there = history::list(&rig.folder());
            assert_eq!(there, rig.history, "the list is as the files are");
            (there[0].pinned, there[0].folder.clone())
        };
        assert_eq!(marks(&rig), (true, Some("Work".into())), "also once written again");
        rig.pin(id, false);
        assert_eq!(marks(&rig), (false, Some("Work".into())));
    }

    #[test]
    fn a_conversation_stays_in_its_folder_with_its_tags() {
        let mut rig = rig();
        let talk = |rig: &mut Rig| {
            rig.new_listed();
            rig.add("Claude");
            rig.say("hello");
            rig.settle();
            rig.keep();
            rig.here.current.unwrap()
        };
        let (first, second) = (talk(&mut rig), talk(&mut rig));
        rig.file_under(second, " Work ");
        rig.file_under(first, "work");
        rig.tag(second, &["a, b".into(), "A".into()]);
        rig.say("more");
        rig.settle();
        rig.keep();
        let folders = |rig: &Rig| {
            let there = history::list(&rig.folder());
            assert_eq!(there, rig.history, "the list is as the files are");
            [first, second].map(|id| there.iter().find(|s| s.id == id).unwrap().folder.clone().unwrap_or_default())
        };
        assert_eq!(folders(&rig), ["Work", "Work"], "in one folder, also once written again");
        assert_eq!(rig.history.iter().find(|s| s.id == second).unwrap().tags, ["a", "b"]);
        rig.rename_folder("Work", "WORK");
        assert_eq!(folders(&rig), ["WORK", "WORK"]);
        // By the name of another folder, the two become one.
        rig.file_under(first, "Play");
        rig.rename_folder("work", "play");
        assert_eq!(folders(&rig), ["Play", "Play"]);
        rig.rename_folder("Play", " ");
        assert_eq!(folders(&rig), ["", ""]);
    }

    #[test]
    fn an_empty_conversation_is_kept_once_anything_was_put_in_it() {
        let mut rig = rig();
        for mark in [None, Some("folder"), Some("tag"), Some("name"), Some("seat"), Some("brief"), Some("file")] {
            std::thread::sleep(Duration::from_millis(3));
            rig.new_listed();
            let id = rig.here.current.unwrap();
            match mark {
                Some("folder") => rig.file_under(id, "Work"),
                Some("tag") => rig.tag(id, &["a".into()]),
                Some("name") => rig.rename(id, "Plans"),
                Some("seat") => rig.add("Claude"),
                Some("brief") => assert!(rig.here.turns.set_brief("Be kind")),
                Some(_) => rig.here.attached.push(attach::upload("a.txt", b"hello".to_vec()).unwrap()),
                None => {}
            }
            rig.keep();
            rig.leave_empty();
            assert_eq!(rig.history.iter().any(|s| s.id == id), mark.is_some(), "{mark:?}");
            rig.new_conversation();
        }
    }

    #[test]
    fn empty_conversations_left_behind_are_gone_at_the_next_start() {
        for keep_empty in [false, true] {
            let mut rig = rig();
            rig.new_listed();
            let empty = rig.here.current.unwrap();
            std::thread::sleep(Duration::from_millis(3));
            rig.open_aside(None);
            let key = *rig.keys().last().unwrap();
            rig.focus(key);
            rig.add("Claude");
            rig.keep();
            let seated = rig.here.current.unwrap();
            let (again, _) = start(Config { keep_empty, ..rig.config.clone() });
            let listed = |id| again.history.iter().any(|s| s.id == id);
            assert_eq!((listed(empty), listed(seated)), (keep_empty, true));
        }
    }

    #[test]
    fn a_conversation_left_keeps_the_files_not_sent_yet() {
        let mut rig = rig();
        rig.new_listed();
        let (left, id) = (rig.here.key, rig.here.current);
        rig.here.attached.push(attach::upload("a.txt", b"hello".to_vec()).unwrap());
        let shown = rig.open_aside(None);
        assert!(rig.focus(shown));
        rig.close_idle(&[shown]);
        assert_eq!(rig.open_aside(id), left, "still open");
        assert_eq!(rig.conversation(left).unwrap().attached.len(), 1);
        // Taken off, nothing holds it any more.
        rig.focus(left);
        rig.unattach(0);
        rig.focus(shown);
        rig.close_idle(&[shown]);
        assert!(rig.conversation(left).is_none());
    }

    #[test]
    fn a_window_whose_conversation_moved_gets_an_unlisted_one() {
        let mut rig = rig();
        rig.new_listed();
        let (moved, id, listed) = (rig.here.key, rig.here.current, rig.history.len());
        let blank = rig.blank_aside();
        assert_ne!(blank, moved);
        assert_eq!((rig.here.key, rig.here.current), (moved, id));
        assert_eq!(rig.conversation(blank).unwrap().current, None);
        assert_eq!(rig.history.len(), listed);
        // Each is shown in a window, so neither is closed.
        rig.close_idle(&[moved, blank]);
        assert_eq!(rig.open_aside(id), moved);
        assert!(rig.focus(blank));
    }

    #[test]
    fn a_muted_conversation_makes_no_sound_when_a_message_comes() {
        let mut rig = rig();
        rig.config.message_sound = true;
        rig.sound_on.store(true, Ordering::Relaxed);
        rig.new_listed();
        rig.add("Claude");
        let pings = |rig: &mut Rig| {
            rig.say("hello");
            rig.settle();
            rig.keep();
            rig.jobs.try_iter().filter(|job| matches!(job, Voicing::Chime(..))).count()
        };
        assert_eq!(pings(&mut rig), 1);
        let id = rig.here.current.unwrap();
        rig.mute(id, true);
        assert_eq!(pings(&mut rig), 0);
        assert!(history::list(&rig.folder())[0].muted, "also once it is written again");
        // Another one is still heard.
        rig.new_listed();
        rig.add("Claude");
        assert_eq!(pings(&mut rig), 1);
        rig.open(id);
        rig.mute(id, false);
        assert_eq!(pings(&mut rig), 1);
    }

    #[test]
    fn a_reply_is_news_also_in_a_conversation_no_window_shows() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        rig.tick(&[]);
        let (key, id) = (rig.here.key, rig.here.current);
        rig.say("hello");
        rig.new_conversation();
        assert_ne!(rig.here.key, key);
        let mut heard = Vec::new();
        let until = Instant::now() + Duration::from_secs(10);
        while heard.is_empty() && Instant::now() < until {
            rig.tick(&[]);
            heard.append(&mut rig.news);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(heard.len(), 1);
        assert_eq!((heard[0].id, &heard[0].what), (id, &news::What::Replied(vec![Who::new("Claude")])));
        rig.tick(&[]);
        assert!(rig.conversation(key).is_none() && rig.news.is_empty());
        // Muted, it says nothing.
        rig.open(id.unwrap());
        rig.mute(id.unwrap(), true);
        rig.tick(&[]);
        rig.say("again");
        rig.settle();
        rig.tick(&[]);
        assert!(rig.news.is_empty());
    }

    #[test]
    fn a_conversation_keeps_its_own_say_on_fair_rotation() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        assert!(rig.here.turns.fair, "on, as in the settings");
        rig.set_fair(Some(false));
        rig.say("@claude hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.fair, Some(false));
        rig.new_like(id);
        assert_eq!((rig.here.own.fair, rig.here.turns.fair), (Some(false), false));
        rig.new_conversation();
        assert_eq!((rig.here.own.fair, rig.here.turns.fair), (None, true));
        rig.load(id);
        assert_eq!((rig.here.own.fair, rig.here.turns.fair), (Some(false), false));
        // Back to the settings, with nothing new said, is written too.
        rig.set_fair(None);
        assert!(rig.here.turns.fair);
        rig.keep();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.fair, None);
    }

    #[test]
    fn seats_are_told_the_time_but_not_characters() {
        let mut rig = rig();
        rig.add("Claude");
        rig.say("hello");
        assert!(rig.here.turns.now.is_some(), "on as shipped");
        assert!(rig.here.turns.lines.iter().all(|line| line.at.is_some()), "stamped before it is asked");
        rig.settle();
        let told = |rig: &mut Rig| rig.sent(0).unwrap().iter().any(|(title, _)| *title == "Time");
        assert!(told(&mut rig));
        rig.set_character(true);
        assert!(!told(&mut rig));
        rig.set_character(false);
        assert!(told(&mut rig));
        let config = Config { tell_time: false, ..rig.config.clone() };
        rig.apply(config);
        assert!(!told(&mut rig));
    }

    #[test]
    fn a_seat_outside_the_rotation_is_known_to_the_turns() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        assert!(rig.here.turns.exempt.is_empty());
        let mut seats = rig.here.cast.clone();
        seats[1].exempt = true;
        let who = seats[1].who();
        rig.edit(seats);
        assert_eq!(rig.here.turns.exempt, [who]);
        rig.say("@claude hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.new_conversation();
        assert!(rig.here.turns.exempt.is_empty());
        rig.load(id);
        assert_eq!(rig.here.turns.exempt, [who]);
    }

    #[test]
    fn a_scenarios_groups_are_its_seats() {
        let mut rig = rig();
        let scene = crate::scenario::Scenario {
            title: "Keep".into(),
            characters: ["Cy", "Bo", "Di"].map(|name| (name.to_string(), String::new())).to_vec(),
            groups: vec![vec!["Guards".into()], vec![], vec!["guards".into()]],
            ..Default::default()
        };
        rig.scenario(&scene, &["Claude".into(), "Claude".into(), "Claude".into()], &[], None, &[]);
        let [cy, bo, di] = ["Cy", "Bo", "Di"].map(Who::new);
        assert_eq!(rig.here.turns.groups(), [(Who::new("Guards"), vec![cy, di])]);
        let mut seats = rig.here.cast.clone();
        seats[1].groups = vec![" Night  shift, guards ".into()];
        rig.edit(seats);
        let now = [(Who::new("Guards"), vec![cy, bo, di]), (Who::new("Night shift"), vec![bo])];
        assert_eq!(rig.here.turns.groups(), now);
        rig.say("@nightshift hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.new_conversation();
        assert!(rig.here.turns.groups().is_empty());
        rig.load(id);
        assert_eq!(rig.here.turns.groups(), now);
        // The one the user plays, or who is left out, is in none.
        rig.scenario(&scene, &["".into(), "Claude".into(), "Claude".into()], &[], Some(0), &[]);
        assert_eq!(rig.here.turns.groups(), [(Who::new("guards"), vec![di])]);
    }

    #[test]
    fn instructions_changed_again_at_the_same_length_are_saved() {
        let mut rig = rig();
        rig.add_all(&["Claude"]);
        rig.say("hello");
        rig.settle();
        rig.brief("Be kind.");
        rig.keep();
        let lines = rig.here.turns.lines.len();
        rig.brief("Be rude.");
        rig.keep();
        assert_eq!(rig.here.turns.lines.len(), lines);
        let saved = history::load(&rig.folder(), rig.here.current.unwrap()).unwrap();
        assert_eq!(saved.lines.last().unwrap().text, "Be rude.");
    }

    #[test]
    fn a_conversation_keeps_its_own_say_on_the_space_after_a_tag() {
        let mut rig = rig();
        rig.add_all(&["Claude"]);
        rig.say("hello");
        rig.settle();
        rig.set_tag_space(Some(false));
        rig.keep();
        let id = rig.here.current.unwrap();
        rig.new_conversation();
        assert_eq!(rig.here.own.tag_space, None, "a new one follows the settings");
        rig.new_like(id);
        assert_eq!(rig.here.own.tag_space, Some(false));
        rig.load(id);
        assert_eq!(rig.here.own.tag_space, Some(false));
        rig.set_tag_space(None);
        rig.keep();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.tag_space, None);
    }

    #[test]
    fn a_conversation_keeps_its_own_say_on_open_notes() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        let draft = rig.here.cast[0].clone();
        let told = |rig: &Rig| prompt::written(&rig.told(0, &draft).unwrap()).contains("can read every note");
        assert!(!told(&rig));
        rig.config.open_notes = true;
        assert!(told(&rig), "it follows the settings");
        rig.set_open_notes(Some(false));
        assert!(!told(&rig));
        rig.say("@claude hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.open_notes, Some(false));
        rig.new_conversation();
        assert_eq!(rig.here.own.open_notes, None);
        rig.load(id);
        assert_eq!(rig.here.own.open_notes, Some(false));
        // Changed with nothing new said, it is written all the same.
        rig.set_open_notes(None);
        rig.keep();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.open_notes, None);
    }

    #[test]
    fn a_conversation_keeps_its_own_say_on_whispers() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        let draft = rig.here.cast[0].clone();
        let told = |rig: &Rig| prompt::written(&rig.told(0, &draft).unwrap()).contains("Whispers:");
        assert!(!told(&rig));
        rig.config.whispers = true;
        assert!(told(&rig), "it follows the settings");
        rig.set_whispers(Some(false));
        assert!(!told(&rig));
        rig.say("@claude hello");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.whispers, Some(false));
        // Changed with nothing new said, it is written all the same.
        rig.set_whispers(None);
        rig.keep();
        assert_eq!(history::load(&rig.folder(), id).unwrap().own.whispers, None);
        rig.set_whispers(Some(false));
        rig.keep();
        rig.new_like(id);
        assert_eq!(rig.here.own.whispers, Some(false));
        rig.new_conversation();
        assert_eq!(rig.here.own.whispers, None);
        rig.load(id);
        assert_eq!(rig.here.own.whispers, Some(false));
    }

    #[test]
    fn who_leaves_before_anything_is_said_was_never_there() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        rig.leave("GPT");
        assert_eq!((rig.seats(), rig.cast()), (vec!["Claude"], vec!["Claude"]));
        assert!(rig.here.turns.lines.is_empty());
        rig.join("GPT");
        assert_eq!(rig.seats(), ["Claude"], "its seat is gone");
    }

    #[test]
    fn coming_and_going_leaves_lines_once_somebody_has_spoken() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        rig.say("@claude hello");
        rig.settle();
        assert_eq!(rig.replies()[0], format!("Claude here, {} seconds", rig.config.request_timeout_secs));
        rig.leave("GPT");
        rig.leave("GPT");
        assert_eq!(rig.traffic(), ["-GPT"]);
        assert_eq!(rig.seats(), ["Claude"]);
        assert_eq!(rig.cast(), ["Claude", "GPT"], "its seat is kept for when it comes back");
        rig.join("GPT");
        rig.join("GPT");
        rig.add("Grok");
        assert_eq!(rig.traffic(), ["-GPT", "+GPT", "+Grok"]);
        assert_eq!(rig.seats(), ["Claude", "GPT", "Grok"]);
        rig.say("@gpt hello");
        rig.settle();
        assert!(rig.replies().iter().any(|said| said.starts_with("GPT here")), "{:?}", rig.replies());
    }

    #[test]
    fn an_edited_seat_keeps_a_name_that_was_spoken() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        let edited = |rig: &Rig, at: usize, name: &str| {
            let mut cast = rig.here.cast.clone();
            cast[at].name = name.into();
            cast[at].model = format!("model of {name}");
            cast
        };
        let cast = edited(&rig, 0, "Iris");
        assert_eq!(rig.edit(cast), ["Iris", "GPT"]);
        assert_eq!(rig.seats(), ["Iris", "GPT"]);
        let cast = edited(&rig, 1, "Iris");
        assert_eq!(rig.edit(cast), ["Iris", "GPT"], "the name is taken");
        rig.say("@iris hello");
        rig.settle();
        assert!(rig.replies()[0].starts_with("Iris here"), "{:?}", rig.replies());
        let cast = edited(&rig, 0, "Vera");
        assert_eq!(rig.edit(cast), ["Iris", "GPT"], "lines know it as Iris");
        assert_eq!(rig.here.cast[0].model, "model of Vera", "the rest is changed all the same");
        assert!(rig.traffic().is_empty());
        // Another number of seats is not an edit.
        rig.edit(Vec::new());
        assert_eq!(rig.cast(), ["Iris", "GPT"]);
    }

    #[test]
    fn a_seat_that_only_came_or_went_can_be_renamed_and_cuts_nobody_off() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        rig.here.cast[0].model = "slow".into();
        rig.reseat(&[]);
        rig.say("@claude hello");
        rig.add("Grok");
        let came = |rig: &Rig, name: &str| {
            rig.here.turns.lines.iter().any(|line| line.speaker == Speaker::Joined(Who::new(name)))
        };
        assert!(came(&rig, "Grok"));
        let mut cast = rig.here.cast.clone();
        cast[2].name = "Vera".into();
        assert_eq!(rig.edit(cast), ["Claude", "GPT", "Vera"]);
        assert_eq!(rig.seats(), ["Claude", "GPT", "Vera"]);
        assert!(came(&rig, "Vera") && !came(&rig, "Grok"));
        assert_ne!(rig.here.turns.phase(), Phase::Idle, "Claude's reply carries on");
        // Gone, it can still be renamed, and does not come back by it.
        rig.leave("Vera");
        let mut cast = rig.here.cast.clone();
        cast[2].name = "Iris".into();
        assert_eq!(rig.edit(cast), ["Claude", "GPT", "Iris"]);
        assert_eq!(rig.seats(), ["Claude", "GPT"]);
        assert!(rig.here.turns.lines.iter().any(|line| line.speaker == Speaker::Left(Who::new("Iris"))));
    }

    #[test]
    fn a_new_order_cuts_nobody_off_and_leaves_no_line() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT", "Grok"]);
        rig.here.cast[0].model = "slow".into();
        rig.reseat(&[]);
        rig.say("@claude hello");
        let lines = rig.here.turns.lines.len();
        rig.order(&["Grok".into(), "Claude".into(), "GPT".into()]);
        assert_eq!(rig.seats(), ["Grok", "Claude", "GPT"]);
        assert_eq!(rig.here.seated.iter().map(|s| s.who.name()).collect::<Vec<_>>(), rig.seats());
        assert_eq!(rig.cast(), ["Claude", "GPT", "Grok"], "the settings know a seat by its place here");
        assert_eq!(rig.here.turns.lines.len(), lines);
        assert!(matches!(rig.here.turns.phase(), Phase::Thinking(who) if who.name() == "Claude"));
        rig.order(&["Grok".into(), "Claude".into()]);
        assert_eq!(rig.seats(), ["Grok", "Claude", "GPT"], "not the same seats");
    }

    #[test]
    fn focus_swaps_conversations_by_key() {
        let mut rig = rig();
        let first = rig.here.key;
        rig.add("Claude");
        let second = rig.aside();
        assert_eq!(rig.here.key, first, "the one worked on stays");
        assert!(rig.focus(second));
        assert!(rig.seats().is_empty());
        rig.add("GPT");
        assert_eq!(rig.conversation(first).unwrap().turns.seats(), [Who::new("Claude")]);
        assert!(!rig.focus(99));
        assert_eq!(rig.here.key, second);
        assert!(rig.focus(first) && rig.focus(first));
        assert_eq!(rig.seats(), ["Claude"]);
        let mut keys = rig.keys();
        keys.sort();
        assert_eq!(keys, [first, second]);
    }

    #[test]
    fn only_conversations_done_and_not_shown_are_closed() {
        let mut rig = rig();
        let here = rig.here.key;
        let [idle, shown, tasked, thinking, called] = std::array::from_fn(|_| rig.aside());
        rig.focus(tasked);
        rig.here.running.push((0, Arc::new(AtomicBool::new(false))));
        rig.focus(thinking);
        rig.add("Claude");
        rig.here.cast[0].model = "slow".into();
        rig.reseat(&[]);
        rig.say("hello");
        rig.focus(called);
        rig.add("GPT");
        rig.start_call();
        rig.focus(here);

        rig.close_idle(&[shown]);
        assert!(!rig.keys().contains(&idle));
        for (key, why) in
            [(here, "worked on"), (shown, "shown"), (tasked, "task"), (thinking, "reply"), (called, "call")]
        {
            assert!(rig.keys().contains(&key), "closed in spite of: {why}");
        }
        assert_eq!(rig.here.key, here);

        rig.end_call();
        rig.focus(tasked);
        rig.here.running.clear();
        rig.focus(thinking);
        rig.cut();
        rig.focus(here);
        rig.close_idle(&[]);
        assert_eq!(rig.keys(), [here]);
    }

    #[test]
    fn a_seats_notes_are_those_it_wrote_and_was_passed() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        rig.say("hello");
        let key = rig.here.key;
        rig.handle(reply(key, 1, "Hi. <note>I am W1</note><note to=\"gpt\">you are B2</note> @me"));
        let notes = |place| serde_json::to_value(rig.notes(place)).unwrap();
        assert_eq!(
            notes(0),
            serde_json::json!([{ "other": null, "text": "I am W1" }, { "other": ["to", "GPT"], "text": "you are B2" }])
        );
        assert_eq!(notes(1), serde_json::json!([{ "other": ["from", "Claude"], "text": "you are B2" }]));
        assert_eq!(rig.notes(2), None);
    }

    /// What the voice thread was given for this reply.
    fn fed(rig: &Rig, reply: u64) -> (Receiver<String>, Arc<AtomicBool>) {
        let job = rig.jobs.try_iter().find_map(|job| match job {
            Voicing::Say { id, text, broken, .. } if id == reply => Some((text, broken)),
            _ => None,
        });
        job.expect("nothing given to the voice")
    }

    #[test]
    fn a_reply_is_given_to_the_voice_as_it_is_written() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        for seat in &mut rig.here.cast {
            seat.model = "slow".into();
        }
        rig.reseat(&[]);
        rig.start_call();
        rig.chiming = 0;
        rig.say("hello");
        let key = rig.here.key;
        let part = |id: u64, text: &str| Event::Part { key, id, text: text.into() };
        rig.gate();
        assert!(rig.mic_open.load(Ordering::Relaxed), "open while it thinks");
        rig.handle(part(1, "Herons wade in the shallows. They"));
        rig.gate();
        assert!(!rig.mic_open.load(Ordering::Relaxed), "shut once it is heard");
        rig.handle(part(1, "Herons wade in the shallows. They hunt fish there. <note>"));

        let (text, broken) = fed(&rig, 1);
        assert_eq!(text.try_iter().collect::<Vec<_>>(), ["Herons wade in the shallows.", "They hunt fish there."]);
        assert_eq!(text.try_recv(), Err(mpsc::TryRecvError::Empty), "more may come");
        let all = "Herons wade in the shallows. They hunt fish there. <note>x1</note> Your turn. @gpt";
        rig.handle(reply(key, 1, all));
        assert_eq!(text.iter().collect::<Vec<_>>(), ["Your turn."], "and then it is closed");
        assert!(!broken.load(Ordering::Relaxed));
        assert_eq!(rig.here.turns.asked(2), None, "the next waits until it is spoken");
        rig.handle(Event::Spoken { key, id: 1 });
        assert_eq!(rig.here.turns.asked(2), Some(Who::new("GPT")));

        // One that fails midway is silenced, and what was heard of it is kept.
        rig.handle(part(2, "I do not agree at all. You"));
        let (text, broken) = fed(&rig, 2);
        rig.handle(Event::Reply { key, id: 2, result: Err("timed out".into()), used: Vec::new() });
        assert!(broken.load(Ordering::Relaxed));
        assert_eq!(text.iter().count(), 1);
        assert!(rig.here.turns.lines.iter().any(|l| l.text == "I do not agree at all."));

        // With sound off nothing is said early.
        rig.cut();
        rig.sound_on.store(false, Ordering::Relaxed);
        rig.say("@claude again");
        let Some(id) = (1..9).find(|id| rig.here.turns.asked(*id).is_some()) else { panic!("nobody asked") };
        rig.handle(part(id, "Herons wade in the shallows. They"));
        assert!(matches!(rig.here.turns.phase(), Phase::Thinking(_)));
        rig.cut();
    }

    #[test]
    fn an_event_goes_to_its_conversation_and_is_dropped_once_that_is_closed() {
        let mut rig = rig();
        let slow = |rig: &mut Rig| {
            rig.add("Claude");
            rig.here.cast[0].model = "slow".into();
            rig.reseat(&[]);
            rig.say("hello");
        };
        let here = rig.here.key;
        slow(&mut rig);
        let [other, closed] = std::array::from_fn(|_| rig.aside());
        for key in [other, closed] {
            rig.focus(key);
            slow(&mut rig);
        }
        let id = rig.here.current.unwrap();
        rig.focus(here);
        rig.delete(id);
        assert!(!rig.keys().contains(&closed));
        // Each waits for a reply 1, so one that goes astray would be taken.
        assert_eq!(rig.here.turns.asked(1), Some(Who::new("Claude")));

        rig.send.send(reply(closed, 1, "too late")).unwrap();
        rig.drain();
        assert!(rig.replies().is_empty());
        assert_eq!(rig.here.key, here);

        rig.send.send(reply(other, 1, "in time")).unwrap();
        rig.drain();
        assert!(rig.replies().is_empty());
        assert_eq!(rig.here.key, here, "the window's conversation is back after the other's event");
        rig.focus(other);
        assert_eq!(rig.replies(), ["in time"]);
    }

    #[test]
    fn a_conversation_is_read_back_as_it_was() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        assert_eq!(rig.here.on, ["chess"], "casino is off by default");
        rig.set_connectors(&["casino".into()]);
        let project = rig.dir.join("app");
        std::fs::create_dir_all(&project).unwrap();
        rig.add_project(&project);
        rig.here.cast[0].instructions = "Be brief.".into();
        rig.say("@claude hello");
        rig.settle();
        rig.leave("GPT");
        rig.tick(&[]);
        let id = rig.here.current.expect("it was given a file");
        let (cast, projects) = (rig.here.cast.clone(), rig.here.projects.clone());
        let lines: Vec<_> = rig.here.turns.lines.iter().map(|l| (l.speaker, l.text.clone())).collect();

        // As after a restart, with other seats in the settings by then.
        let mut config = rig.config.clone();
        config.seats.clear();
        let (mut again, _jobs) = start(config);
        assert_eq!(again.history.iter().map(|s| s.id).collect::<Vec<_>>(), [id]);
        again.open(id);
        assert_eq!(again.here.current, Some(id));
        assert_eq!(again.here.turns.seats(), [Who::new("Claude")]);
        assert_eq!(again.here.cast, cast);
        assert_eq!(again.here.on, ["casino"]);
        assert_eq!(again.here.projects, projects);
        assert_eq!(again.here.turns.lines.iter().map(|l| (l.speaker, l.text.clone())).collect::<Vec<_>>(), lines);
        assert_eq!(again.here.seated[0].open.connectors, ["casino"]);
        assert_eq!(again.here.seated[0].open.projects, ["app"]);
        // Opened and left alone, it is not written again.
        assert!(again.written() == again.here.saved);
        // Open already: no second copy of it.
        let key = again.here.key;
        assert_eq!(again.open_aside(Some(id)), key);
    }

    #[test]
    fn new_settings_leave_every_conversations_own_seats() {
        let mut rig = rig();
        let first = rig.here.key;
        rig.add_all(&["Claude", "GPT"]);
        let second = rig.aside();
        rig.focus(second);
        rig.add("Grok");
        rig.focus(first);
        let casts = [first, second].map(|key| rig.conversation(key).unwrap().cast.clone());

        let mut new = rig.config.clone();
        new.seats.truncate(1);
        new.seats[0].name = "Iris".into();
        new.seats[0].model = "other".into();
        new.request_timeout_secs = 7;
        new.reply_cap = 1;
        new.name = "Grace".into();
        assert!(rig.apply(new));
        assert!(rig.dir.join("roundtable.toml").is_file());
        assert_eq!(rig.here.key, first);

        for (key, (cast, seats)) in
            [first, second].into_iter().zip(casts.iter().zip([vec!["Claude", "GPT"], vec!["Grok"]]))
        {
            rig.focus(key);
            assert_eq!(&rig.here.cast, cast);
            assert_eq!(rig.seats(), seats);
            assert!(rig.here.turns.lines.is_empty());
            assert_eq!((rig.here.turns.cap, rig.here.turns.me()), (1, "Grace"));
            // Seated anew: the same seat answers, with the new timeout.
            rig.say("hello");
            rig.settle();
            assert_eq!(rig.replies(), [format!("{} here, 7 seconds", seats[0])]);
        }
    }

    /// A phone, and what it was sent.
    fn phone(id: u64) -> (Far, Receiver<Out>) {
        let (send, sent) = mpsc::channel();
        (Far::new(id, "Pixel", Box::new(move |out| drop(send.send(out)))), sent)
    }

    #[test]
    fn the_voices_and_the_apps_sounds_have_a_volume_each() {
        let mut rig = rig();
        rig.add("Claude");
        let heard = |rig: &Rig| (rig.volume.load(Ordering::Relaxed), rig.sound_volume.load(Ordering::Relaxed));
        let saved = |rig: &Rig| {
            let config = Config::load_from(rig.dir.clone()).unwrap();
            (config.volume, config.sound_volume)
        };
        rig.keep_volumes(40, 700);
        assert_eq!((heard(&rig), saved(&rig), rig.volumes()), ((40, 100), (40, 100), Some((40, 100))));
        rig.set_volumes(10, 20);
        assert_eq!((heard(&rig), saved(&rig), rig.volumes()), ((10, 20), (40, 100), Some((40, 100))));
        let louder = Config { volume: 30, sound_volume: 60, ..rig.config.clone() };
        rig.apply(louder);
        assert_eq!((heard(&rig), saved(&rig)), ((30, 60), (30, 60)));

        rig.start_call_on(phone(4).0, false);
        assert_eq!(rig.volumes(), None, "the phone has its own");
        rig.end_call();
        assert_eq!(rig.volumes(), Some((30, 60)));
    }

    #[test]
    fn a_call_moves_to_a_phone_and_back() {
        let mut rig = rig();
        rig.add("Claude");
        rig.sound_on.store(false, Ordering::Relaxed);
        rig.set_mic(false);
        rig.start_call();
        let number = rig.site.number();
        let chimes = |rig: &Rig| {
            let place = |job| match job {
                Voicing::Chime(_, Place::Here) => Some("here"),
                Voicing::Chime(_, Place::Far(_)) => Some("phone"),
                _ => None,
            };
            rig.jobs.try_iter().filter_map(place).collect::<Vec<_>>()
        };
        assert!(chimes(&rig).is_empty(), "sound is off here");

        rig.start_call_on(phone(4).0, false);
        assert!(rig.calling() && rig.call_on(4) && !rig.call_on(5));
        assert_eq!(rig.call_place().as_deref(), Some("Pixel"));
        assert!(rig.site.number() != number, "the threads notice");
        assert!(rig.mic_on && rig.sound(), "with switches of its own");
        rig.set_mic(false);
        rig.set_mic(true);
        assert!(!rig.config.mic, "which are not kept");
        let number = rig.site.number();
        rig.start_call_on(phone(4).0, false);
        assert_eq!(rig.site.number(), number, "it is there already");
        assert_eq!(chimes(&rig), ["phone"]);

        rig.start_call();
        assert!(rig.calling() && !rig.call_on(4) && rig.call_place().is_none());
        assert!(!rig.mic_on && !rig.sound(), "as they were");
        assert_eq!(chimes(&rig), ["phone"], "its end is heard where it was");
        rig.end_call();
        assert!(!rig.live());
    }

    #[test]
    fn a_seat_is_talked_over_only_where_that_is_on() {
        let speaking = |rig: &Rig| matches!(rig.here.turns.phase(), Phase::Speaking(_));
        let hear = |rig: &mut Rig, heard| {
            let run = rig.listened;
            rig.handle(Event::Mic { run, heard });
            rig.tick(&[]);
        };
        let called = |over: bool, phoned: Option<bool>| {
            let mut rig = rig();
            rig.config.stt.talk_over = over;
            rig.add("Claude");
            match phoned {
                Some(over) => rig.start_call_on(phone(4).0, over),
                None => rig.start_call(),
            }
            rig.chiming = 0;
            rig.quiet_until = Instant::now();
            rig.say("hello");
            rig.settle_until(speaking);
            rig.tick(&[]);
            rig
        };
        // Off, here or on the phone whatever is set here, the mic is shut and nothing is cut off.
        for (over, phoned) in [(false, None), (true, Some(false))] {
            let mut rig = called(over, phoned);
            assert!(!rig.mic_open());
            hear(&mut rig, Heard::Sure);
            assert!(speaking(&rig));
        }
        for (over, phoned) in [(true, None), (false, Some(true))] {
            let mut rig = called(over, phoned);
            assert!(rig.mic_open());
            hear(&mut rig, Heard::Speaking);
            assert!(speaking(&rig), "it may be a click");
            hear(&mut rig, Heard::Sure);
            assert!(!speaking(&rig));
            assert!(rig.here.turns.lines.last().unwrap().text.ends_with("[cut off by Ada]"));
            hear(&mut rig, Heard::Working);
            hear(&mut rig, Heard::Text("wait a moment".into()));
            assert!(rig.here.turns.lines.iter().any(|line| line.text == "wait a moment"));
            // One that begins while you talk is cut off as well, and the end of one shuts nothing.
            rig.settle_until(speaking);
            rig.mic = Mic::Talking;
            rig.tick(&[]);
            assert!(!speaking(&rig) && rig.mic_open());
        }
    }

    #[test]
    fn with_a_talk_key_the_mic_is_open_while_it_is_held() {
        let speaking = |rig: &Rig| matches!(rig.here.turns.phase(), Phase::Speaking(_));
        let mut rig = rig();
        rig.add("Claude");
        rig.talk_key(Some(false));
        rig.start_call();
        (rig.mic, rig.voices_ready) = (Mic::Waiting, true);
        rig.chiming = 0;
        rig.quiet_until = Instant::now();
        rig.tick(&[]);
        assert!(!rig.mic_open() && rig.status().ends_with("hold the talk key to speak"));
        assert!(!rig.mic_over.load(Ordering::Relaxed), "nothing was begun");
        rig.say("hello");
        rig.settle_until(speaking);
        rig.tick(&[]);
        assert!(speaking(&rig) && !rig.mic_open());

        // Pressed, it takes the floor. What was said until it is let go of is heard after that.
        rig.talk_key(Some(true));
        rig.tick(&[]);
        assert!(!speaking(&rig) && rig.mic_open());
        rig.talk_key(Some(false));
        rig.tick(&[]);
        rig.tick(&[]);
        assert!(!rig.mic_open() && rig.mic_over.load(Ordering::Relaxed), "until the thread that listens has seen it");
        let run = rig.listened;
        rig.handle(Event::Mic { run, heard: Heard::Text("one moment".into()) });
        assert!(rig.here.turns.lines.iter().any(|line| line.text == "one moment"));

        // Muted it opens nothing, and a call on a phone goes by the phone alone.
        rig.set_mic(false);
        rig.talk_key(Some(true));
        rig.tick(&[]);
        assert!(!rig.mic_open());
        rig.set_mic(true);
        rig.talk_key(Some(false));
        rig.start_call_on(phone(4).0, false);
        rig.cut();
        rig.chiming = 0;
        rig.quiet_until = Instant::now();
        rig.tick(&[]);
        assert!(rig.mic_open());
    }

    #[test]
    fn the_call_is_cut_off_from_anywhere() {
        let speaking = |rig: &Rig| matches!(rig.here.turns.phase(), Phase::Speaking(_));
        let mut rig = rig();
        rig.add("Claude");
        let called = rig.here.key;
        rig.start_call();
        rig.say("hello");
        rig.settle_until(speaking);
        let other = rig.aside();
        rig.focus(other);
        rig.cut_call(Some(other));
        assert_eq!(rig.here.key, other);
        rig.focus(called);
        assert!(!speaking(&rig));
    }

    #[test]
    fn the_mic_is_shut_until_the_phone_has_played_everything() {
        let mut rig = rig();
        rig.add("Claude");
        let (far, sent) = phone(4);
        rig.start_call_on(far.clone(), false);
        // The voice thread, with a voice that makes a second of sound of anything.
        struct Hum;
        impl tts::Voice for Hum {
            fn say(&mut self, _: &str) -> Result<tts::Audio> {
                Ok(tts::Audio { samples: vec![0.1; 24_000], rate: 24_000 })
            }
        }
        rig.chiming = 0;
        rig.say("hello");
        rig.settle_until(|rig| matches!(rig.here.turns.phase(), Phase::Speaking(_)));
        let (text, _) = fed(&rig, 1);
        let playing = std::thread::spawn(move || play(&mut Hum, &far, &text, &|| false));
        rig.gate();
        assert!(!rig.mic_open());
        let mut got = 0;
        while got < 24_000 {
            if let Out::Sound { pcm, .. } = sent.recv_timeout(Duration::from_secs(5)).unwrap() {
                got += pcm.len() / 2;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(!playing.is_finished(), "sent, but not played");
        rig.site.far().unwrap().played(0, 24_000);
        assert_eq!(playing.join().unwrap(), None);
        let key = rig.here.key;
        rig.handle(Event::Spoken { key, id: 1 });
        rig.quiet_until = Instant::now();
        rig.gate();
        assert!(rig.mic_open());

        // Cut off, it is quiet at once.
        audio::Speaker::play(&rig.site.far().unwrap(), &tts::Audio { samples: vec![0.1; 24_000], rate: 24_000 });
        rig.say("hello again");
        rig.cut();
        assert!(sent.try_iter().any(|out| matches!(out, Out::Hush(_))));
    }

    #[test]
    fn a_call_ends_when_its_phone_stays_away_or_shows_something_else() {
        let mut rig = rig();
        rig.add("Claude");
        let (far, _sent) = phone(4);
        rig.start_call_on(far.clone(), false);
        let key = rig.here.key;
        rig.hang_up(4, Some(key));
        rig.hang_up(5, None);
        far.lose();
        rig.tick(&[]);
        assert!(rig.calling(), "it may come back");
        far.lost_since(Instant::now() - crate::place::GRACE - Duration::from_secs(1));
        rig.tick(&[]);
        assert!(!rig.live());

        rig.start_call_on(phone(4).0, false);
        rig.hang_up(4, None);
        assert!(!rig.live());
    }

    #[test]
    fn a_call_can_start_again_once_the_microphone_is_back() {
        let mut rig = rig();
        rig.add("Claude");
        rig.handle(Event::Mic { run: 1, heard: Heard::Ready });
        rig.start_call();
        let call = rig.site.number();
        let gone = |call| Event::Mic { run: 1, heard: Heard::NoMic { call, why: "none found".into() } };
        rig.handle(gone(call));
        assert!(!rig.live() && rig.mic == Mic::Waiting && rig.mic_on);
        assert!(rig.here.turns.lines.last().unwrap().text.contains("none found"));
        rig.start_call();
        assert!(rig.calling());
        rig.handle(gone(call));
        assert!(rig.calling(), "it was said of the call before");

        // Without the speech model there is no use in trying.
        rig.handle(Event::Mic { run: 1, heard: Heard::Failed("no model".into()) });
        rig.start_call();
        assert!(!rig.live());
    }

    #[test]
    fn the_status_says_which_seat_it_is_about() {
        let mut rig = rig();
        rig.add("Claude");
        rig.voices_ready = true;
        assert_eq!(rig.status_about(), None);
        rig.say("hello");
        assert!(rig.status().starts_with("Claude is thinking"));
        assert_eq!(rig.status_about(), Some(Who::new("Claude")));
        rig.settle();
        assert!(rig.status().starts_with("Claude handed back to you"));
        assert_eq!(rig.status_about(), Some(Who::new("Claude")));
        // Said instead of who handed back.
        rig.voices_ready = false;
        assert_eq!((rig.status().as_str(), rig.status_about()), ("Loading voices…", None));
    }

    #[test]
    fn without_a_speaker_no_reply_fails() {
        let mut rig = rig();
        rig.add("Claude");
        rig.start_call();
        rig.handle(Event::Soundless("none found".into()));
        let last = rig.here.turns.lines.last().unwrap();
        assert!(last.speaker == Speaker::Note && last.text.contains("none found"));
        assert!(rig.calling());
    }

    #[test]
    fn voice_is_turned_off_and_on_again() {
        let mut rig = rig();
        rig.add("Claude");
        rig.handle(Event::Mic { run: 1, heard: Heard::Ready });
        rig.start_call();
        assert!(rig.calling());
        let turned = |rig: &mut Rig, on: bool| {
            let mut config = rig.config.clone();
            config.plugins.insert("voice".into(), on);
            rig.apply(config);
        };
        let reloaded = |rig: &Rig| {
            let voices =
                rig.jobs.try_iter().filter_map(|job| if let Voicing::Reload(new) = job { Some(new) } else { None });
            voices.last().map(|new| new.seats.len())
        };
        reloaded(&rig);

        turned(&mut rig, false);
        assert!(!rig.live() && rig.listening.is_none(), "the call ends and nobody listens");
        assert_eq!(reloaded(&rig), Some(0), "the voices are let go");
        rig.start_call();
        assert!(!rig.calling());
        rig.handle(Event::Mic { run: 1, heard: Heard::Failed("late".into()) });
        assert!(rig.mic != Mic::Broken, "what the old thread still says is dropped");
        rig.handle(Event::Voices(None));
        assert_eq!(rig.status(), "Type below");

        turned(&mut rig, true);
        assert!(rig.listening.is_some() && rig.deaf.is_none());
        assert_eq!(reloaded(&rig), Some(1));
        rig.handle(Event::Mic { run: 1, heard: Heard::Failed("late".into()) });
        assert!(rig.mic == Mic::Loading);
        rig.handle(Event::Mic { run: 2, heard: Heard::Ready });
        rig.start_call();
        assert!(rig.calling());
    }

    #[test]
    fn with_hand_off_turned_off_nothing_is_run() {
        let mut rig = rig();
        let folder = rig.dir.clone();
        rig.add_project(&folder);
        let name = rig.here.projects[0].name.clone();
        let asked = rig.here.turns.hand(&name, "add a test").unwrap();
        rig.here.turns.lines[asked].speaker = Speaker::Task { by: HUMAN, job: crate::turns::Job::Asked };
        rig.config.plugins.insert("handoff".into(), false);
        rig.run_task(asked);
        rig.hand(&name, "and another");
        assert!(rig.here.running.is_empty());
        assert_eq!(rig.here.turns.task(asked).map(|task| task.1), Some(crate::turns::Job::Asked), "it waits");
        assert!(rig.here.turns.lines.last().unwrap().text.contains("Code hand-off is off"));
    }

    #[cfg(not(windows))]
    #[test]
    fn a_command_runs_only_as_the_user_said() {
        let mut rig = rig();
        rig.new_listed();
        rig.add("Claude");
        let folder = rig.dir.clone();
        rig.add_project(&folder);
        let name = rig.here.projects[0].name.clone();
        let id = rig.here.current;
        // The user says something, which Claude is asked to answer.
        let asked = |rig: &mut Rig| {
            // Whatever is being said is done.
            let _ = rig.here.turns.cut();
            match rig.here.turns.typed("go on")[..] {
                [.., Action::Ask { id, .. }] => id,
                ref other => panic!("{other:?}"),
            }
        };
        // Claude asks for a command: the line it is on.
        let ask = |rig: &mut Rig, command: &str| {
            let id = asked(rig);
            let text = format!("Ok. <command project=\"{name}\">{command}</command>");
            let key = rig.here.key;
            rig.handle(Event::Reply { key, id, result: Ok(Answer { text, ..Answer::default() }), used: Vec::new() });
            rig.here.turns.lines.iter().rposition(|line| matches!(line.speaker, Speaker::Command { .. }))
        };
        let job = |rig: &Rig, at: usize| rig.here.turns.asked_command(at).unwrap().1;
        let ends = |rig: &mut Rig| {
            let began = Instant::now();
            while !rig.here.running.is_empty() && began.elapsed() < Duration::from_secs(20) {
                rig.drain();
                std::thread::sleep(Duration::from_millis(5));
            }
            rig.here.turns.lines.iter().rev().find(|l| matches!(l.speaker, Speaker::Output(_))).unwrap().text.clone()
        };
        assert_eq!(ask(&mut rig, "echo hi"), None, "the plugin is off");
        rig.config.plugins.insert(plugin::commands::ID.into(), true);

        let at = ask(&mut rig, "echo hi").unwrap();
        assert!(job(&rig, at) == turns::Job::Asked && rig.here.running.is_empty(), "it waits");
        rig.run_command(at).unwrap();
        assert!(rig.run_command(at).is_err() && !rig.here.idle());
        assert_eq!((ends(&mut rig).as_str(), job(&rig, at)), ("Exit code 0\nhi", turns::Job::Done));
        assert_eq!(job(&rig, at), turns::Job::Done);
        let at = ask(&mut rig, "echo hi").unwrap();
        assert_eq!(job(&rig, at), turns::Job::Asked, "once is not always");

        // That very one alone, from now on.
        rig.always_command(at).unwrap();
        ends(&mut rig);
        let at = ask(&mut rig, "echo hi").unwrap();
        assert_eq!(job(&rig, at), turns::Job::Running);
        let other = ask(&mut rig, "echo hi; ls").unwrap();
        assert_eq!(job(&rig, other), turns::Job::Asked);
        assert!(rig.run_command(other).unwrap_err().to_string().contains("running in"), "one at a time");
        ends(&mut rig);
        rig.forget_command(&name, "echo hi");
        let at = ask(&mut rig, "echo hi").unwrap();
        assert_eq!(job(&rig, at), turns::Job::Asked);
        rig.drop_task(at);
        assert!(job(&rig, at) == turns::Job::Dropped && rig.run_command(at).is_err());

        // All of them, until ten have run since the user spoke.
        rig.set_commands_auto(&name, true);
        assert_eq!(job(&rig, other), turns::Job::Asked, "what waited still does");
        let at = ask(&mut rig, "false").unwrap();
        assert_eq!((ends(&mut rig).as_str(), job(&rig, at)), ("Exit code 1", turns::Job::Failed));
        let id_now = asked(&mut rig);
        for _ in 0..MAX_COMMANDS_ALONE {
            rig.here.turns.note("");
            rig.here.turns.lines.last_mut().unwrap().speaker =
                Speaker::Command { by: Who::new("Claude"), job: turns::Job::Done };
        }
        let text = format!("<command project=\"{name}\">ls</command>");
        let key = rig.here.key;
        rig.handle(Event::Reply {
            key,
            id: id_now,
            result: Ok(Answer { text, ..Answer::default() }),
            used: Vec::new(),
        });
        assert!(rig.here.running.is_empty() && rig.here.turns.lines.iter().any(|line| line.text == ENOUGH_COMMANDS));

        // Neither goes along to a conversation like it, and with the plugin off nothing runs.
        rig.here.projects[0].commands.push("ls".into());
        assert!(rig.may_command(&rig.here.projects[0], "ls"));
        rig.new_like(id.unwrap());
        assert!(rig.here.projects.len() == 1 && !rig.may_command(&rig.here.projects[0], "ls"));
        rig.set_commands_auto(&name, true);
        rig.config.plugins.insert(plugin::commands::ID.into(), false);
        assert!(!rig.may_command(&rig.here.projects[0], "ls"));
    }

    /// A project whose folder is not there, so that work in it fails before a code agent starts.
    fn nowhere(rig: &mut Rig, name: &str) {
        let path = rig.dir.join("gone").join(name);
        rig.here.projects.push(Project::new(name, &path));
    }

    /// A seat's reply that hands off work to each of these projects comes in. Returns the tasks' lines.
    fn hands_off(rig: &mut Rig, to: &[&str]) -> Vec<usize> {
        let before = rig.here.turns.lines.len();
        let actions = rig.here.turns.typed("go on");
        let Some(Action::Ask { id, .. }) = actions.last() else { panic!("{actions:?}") };
        let text = to.iter().map(|name| format!("<task project=\"{name}\">Fix it.</task>")).collect::<String>();
        let key = rig.here.key;
        let result = Ok(Answer { text, ..Answer::default() });
        rig.handle(Event::Reply { key, id: *id, result, used: Vec::new() });
        (before..rig.here.turns.lines.len()).filter(|at| rig.here.turns.task(*at).is_some()).collect()
    }

    fn job(rig: &Rig, at: usize) -> turns::Job {
        rig.here.turns.task(at).unwrap().1
    }

    #[test]
    fn the_project_has_the_last_say_on_running_alone_then_the_conversation() {
        let mut rig = rig();
        nowhere(&mut rig, "app");
        for app in [false, true] {
            rig.config.handoff_auto = app;
            for own in [None, Some(false), Some(true)] {
                rig.set_auto_run(own);
                for project in [None, Some(false), Some(true)] {
                    rig.set_project_auto("app", project);
                    let on = rig.runs_alone(&rig.here.projects[0]);
                    assert_eq!(on, project.or(own).unwrap_or(app), "{app} {own:?} {project:?}");
                }
            }
        }
        rig.config.plugins.insert("handoff".into(), false);
        assert!(!rig.runs_alone(&rig.here.projects[0]));
    }

    #[test]
    fn work_runs_alone_only_where_it_may_and_one_at_a_time() {
        let mut rig = rig();
        rig.add("Claude");
        nowhere(&mut rig, "app");
        nowhere(&mut rig, "site");
        let old = hands_off(&mut rig, &["app"])[0];
        assert_eq!(job(&rig, old), turns::Job::Asked, "it is off at first");
        assert!(rig.here.turns.queued.is_empty());
        rig.set_project_auto("app", Some(true));
        let tasks = hands_off(&mut rig, &["app", "app", "site", "elsewhere"]);
        let jobs: Vec<_> = tasks.iter().map(|at| job(&rig, *at)).collect();
        assert_eq!(jobs, [turns::Job::Running, turns::Job::Asked, turns::Job::Asked, turns::Job::Asked]);
        assert_eq!(rig.here.turns.queued, [tasks[1]], "the others wait for the user");
        rig.settle_until(|rig| job(rig, tasks[1]) == turns::Job::Failed);
        assert!(rig.here.turns.queued.is_empty());
        let waits = [old, tasks[2], tasks[3]];
        assert!(waits.iter().all(|at| job(&rig, *at) == turns::Job::Asked), "what waited is not run by turning it on");
    }

    #[test]
    fn queued_work_waits_for_you_once_it_is_not_to_run_alone() {
        let mut rig = rig();
        rig.add("Claude");
        nowhere(&mut rig, "app");
        rig.set_auto_run(Some(true));
        let tasks = hands_off(&mut rig, &["app", "app", "app"]);
        assert_eq!(rig.here.turns.queued, tasks[1..]);
        rig.drop_task(tasks[1]);
        assert_eq!((job(&rig, tasks[1]), rig.here.turns.queued.as_slice()), (turns::Job::Dropped, &tasks[2..]));
        rig.set_auto_run(None);
        assert!(rig.here.turns.queued.is_empty());
        assert_eq!(job(&rig, tasks[2]), turns::Job::Asked);
    }

    #[test]
    fn always_run_runs_this_and_what_comes_after() {
        let mut rig = rig();
        rig.add("Claude");
        nowhere(&mut rig, "app");
        let tasks = hands_off(&mut rig, &["app", "app"]);
        rig.always_run(tasks[0]);
        assert_eq!((job(&rig, tasks[0]), job(&rig, tasks[1])), (turns::Job::Running, turns::Job::Asked));
        assert_eq!(rig.here.projects[0].auto, Some(true));
        rig.always_run(tasks[1]);
        assert_eq!(rig.here.turns.queued, [tasks[1]], "after the one that runs");
    }

    #[test]
    fn after_five_tasks_the_next_waits_until_you_say_something() {
        let mut rig = rig();
        rig.add("Claude");
        nowhere(&mut rig, "app");
        rig.set_auto_run(Some(true));
        let tasks = hands_off(&mut rig, &["app"; 7]);
        rig.settle_until(|rig| rig.here.running.is_empty() && rig.here.turns.queued.is_empty());
        let ran = tasks.iter().filter(|at| job(&rig, **at) == turns::Job::Failed).count();
        assert_eq!(ran, MAX_ALONE);
        assert_eq!(rig.here.turns.lines.iter().filter(|line| line.text == ENOUGH).count(), 1, "said once");
        rig.settle();
        let next = hands_off(&mut rig, &["app"])[0];
        assert_eq!(job(&rig, next), turns::Job::Running);
    }

    #[test]
    fn a_conversation_with_a_task_running_is_not_idle() {
        let mut conversation = Conversation::new(1, &Config::default(), Vec::new());
        assert!(conversation.idle());
        conversation.running.push((0, Arc::new(AtomicBool::new(false))));
        assert!(!conversation.idle(), "it would be closed under the task");
    }

    #[test]
    fn a_command_is_carried_out_or_refused() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        rig.here.attached.push(attach::upload("a.txt", b"hello".to_vec()).unwrap());
        assert!(rig.command(&[], "/mee waves", true).is_err());
        assert_eq!(rig.here.attached.len(), 1, "what is refused keeps its files");
        rig.command(&[], "/it it rains", false).unwrap();
        assert!(rig.here.attached.is_empty() && rig.here.idle());
        let last = |rig: &Rig| rig.here.turns.lines.last().unwrap().clone();
        assert_eq!((last(&rig).deed, last(&rig).files.len()), (Deed::Happened, 1));

        rig.command(&[], "/roll 2d6", false).unwrap();
        assert!(last(&rig).text.starts_with("Ada rolls 2d6: "), "{:?}", last(&rig));
        rig.command(&[], "/to gpt psst", false).unwrap();
        assert_eq!(last(&rig).speaker, Speaker::Aside { from: HUMAN, to: Who::new("GPT") });
        rig.command(&["Claude".into()], "/me winks", false).unwrap();
        assert_eq!(last(&rig).speaker, Speaker::Aside { from: HUMAN, to: Who::new("Claude") });
        assert_eq!(last(&rig).deed, Deed::Did);

        rig.command(&[], "/next GPT", true).unwrap();
        assert!(rig.command(&[], "/next", true).is_err(), "GPT has the floor");
    }

    fn note(name: &str) -> Upload {
        attach::upload(name, b"some text".to_vec()).unwrap()
    }

    #[test]
    fn a_message_taken_back_has_its_files_again() {
        let mut rig = rig();
        rig.add_all(&["Claude", "GPT"]);
        rig.attach(note("a.txt")).unwrap();
        rig.tell(&["Claude".into(), "GPT".into()], Deed::Did, "waves", true);
        rig.keep();
        let kept = rig.file_path("a.txt").unwrap();
        let at = rig.here.turns.lines.len() - 1;
        let (text, to) = rig.take_back(at).unwrap();
        assert_eq!((text.as_str(), to), ("/me waves", vec!["Claude".to_string(), "GPT".to_string()]));
        assert_eq!(rig.here.attached.len(), 1);
        assert!(!kept.exists());
        assert!(rig.here.idle(), "nobody answers");
        let said = |l: &turns::Line| matches!(l.speaker, Speaker::Aside { .. });
        assert!(!rig.here.turns.lines.iter().any(said));
    }

    #[test]
    fn an_older_message_is_edited_asked_again_and_deleted() {
        let mut rig = rig();
        rig.add("Claude");
        let mine = |rig: &Rig| rig.here.turns.lines.iter().position(|l| l.speaker == Speaker::Human).unwrap();
        rig.attach(note("a.txt")).unwrap();
        rig.say("one");
        rig.settle();
        rig.attach(note("b.txt")).unwrap();
        rig.say("two");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        let saved = |rig: &Rig| history::load(&rig.folder(), id).unwrap().lines;

        // Further up than the last line, and saved all the same.
        let (at, edition) = (mine(&rig), rig.here.turns.edition);
        rig.amend(at, "ONE").unwrap();
        assert!(rig.unchanged(edition).is_err());
        rig.keep();
        assert!(saved(&rig).iter().any(|l| l.text == "ONE" && l.edited));

        // What is being written keeps its own file; what is gone does not.
        rig.attach(note("c.txt")).unwrap();
        rig.ask_again(at, "uno").unwrap();
        assert_eq!(rig.here.attached.len(), 1);
        assert!(rig.file_path("a.txt").is_some() && rig.file_path("b.txt").is_none());
        rig.settle();
        rig.keep();
        let lines = saved(&rig);
        let mine_now: Vec<_> = lines.iter().filter(|l| l.speaker == Speaker::Human).collect();
        assert_eq!((mine_now.len(), mine_now[0].text.as_str(), mine_now[0].files.len()), (1, "uno", 1));
        assert!(lines.iter().all(|l| l.at.is_some()));
        assert!(lines.iter().any(|l| matches!(l.speaker, Speaker::Model(_))));

        let at = mine(&rig);
        rig.delete_line(at, true).unwrap();
        assert!(rig.file_path("a.txt").is_none());
        assert!(saved(&rig).iter().all(|l| matches!(l.speaker, Speaker::Joined(_))));
    }

    #[test]
    fn a_reaction_to_an_older_message_is_saved_and_stops_nothing() {
        let mut rig = rig();
        rig.add("Claude");
        rig.say("one");
        rig.settle();
        rig.say("two");
        rig.settle();
        rig.keep();
        let id = rig.here.current.unwrap();
        let at = rig.here.turns.lines.iter().position(|l| matches!(l.speaker, Speaker::Model(_))).unwrap();
        let (lines, edition) = (rig.here.turns.lines.len(), rig.here.turns.edition);
        rig.react(at, "👍").unwrap();
        rig.settle();
        rig.keep();
        assert_eq!(rig.here.turns.lines.len(), lines, "nobody answers it");
        assert!(rig.unchanged(edition).is_ok());
        let saved = |rig: &Rig| history::load(&rig.folder(), id).unwrap().lines;
        assert_eq!(saved(&rig)[at].reactions, [turns::Reaction { by: HUMAN, emoji: "👍".into() }]);
        rig.react(at, "👍").unwrap();
        rig.keep();
        assert!(saved(&rig)[at].reactions.is_empty());
    }

    #[test]
    fn a_seat_reacts_only_with_the_setting_on() {
        let mut rig = rig();
        rig.add("Claude");
        assert!(rig.here.turns.reacting.is_empty());
        let mut seats = rig.here.cast.clone();
        seats[0].reacts = true;
        let who = seats[0].who();
        rig.edit(seats);
        assert_eq!(rig.here.turns.reacting, [who]);
    }

    #[test]
    fn the_user_can_speak_while_pictures_are_drawn_and_the_rest_is_said_after() {
        let mut rig = rig();
        rig.add("Claude");
        rig.start_call();
        let actions = rig.here.turns.typed("a cabin, please");
        let Some(Action::Ask { id, .. }) = actions.last() else { panic!("{actions:?}") };
        let (key, id) = (rig.here.key, *id);
        let begun = "Here is your cabin in the snow, as you asked. ";
        rig.handle(Event::Part { key, id, text: begun.into() });
        assert!(matches!(rig.here.turns.phase(), Phase::Speaking(_)));
        rig.handle(Event::Drawing { key, id });
        assert!(rig.here.feed.is_none(), "the voice can end");
        assert!(matches!(rig.here.turns.phase(), Phase::Speaking(_)), "it is not done yet");
        rig.handle(Event::Spoken { key, id });
        assert!(matches!(rig.here.turns.phase(), Phase::Thinking(_)));
        let result = Ok(Answer { text: format!("{begun}Do you like it?"), ..Answer::default() });
        rig.handle(Event::Reply { key, id, result, used: Vec::new() });
        assert!(matches!(rig.here.turns.phase(), Phase::Speaking(_)));
        let mut said = Vec::new();
        while let Ok(job) = rig.jobs.try_recv() {
            if let Voicing::Say { text, .. } = job {
                said.push(text.try_iter().collect::<String>());
            }
        }
        assert_eq!(said, [begun.trim(), "Do you like it?"]);
        rig.handle(Event::Spoken { key, id });
        assert!(matches!(rig.here.turns.phase(), Phase::Idle));
    }

    #[test]
    fn a_picture_drawn_for_a_reply_is_kept_on_its_line_whether_or_not_the_seat_may_send_files() {
        let mut rig = rig();
        rig.add("Claude");
        let actions = rig.here.turns.typed("a cabin, please");
        let Some(Action::Ask { id, .. }) = actions.last() else { panic!("{actions:?}") };
        let png = b"\x89PNG\r\n\x1a\nnot much of one".to_vec();
        let refused = vec!["b.png was not drawn: timed out".to_string()];
        let drawn = Drawn { pictures: vec![("a.png".into(), png.clone())], refused: refused.clone() };
        let result = Ok(Answer { text: "Here.".into(), drawn, ..Answer::default() });
        let key = rig.here.key;
        rig.handle(Event::Reply { key, id: *id, result, used: Vec::new() });
        let line = rig.here.turns.lines.iter().find(|l| matches!(l.speaker, Speaker::Model(_))).unwrap();
        assert_eq!((line.text.as_str(), line.files.as_slice()), ("Here.", ["a.png".to_string()].as_slice()));
        assert_eq!(std::fs::read(rig.file_path("a.png").unwrap()).unwrap(), png);
        assert!(rig.here.turns.lines.iter().any(|l| l.text == refused[0]));
    }

    #[test]
    fn a_task_is_found_after_a_line_before_it_was_deleted() {
        let mut rig = rig();
        rig.add("Claude");
        rig.say("one");
        rig.settle();
        let task = rig.here.turns.hand("app", "Fix it").unwrap();
        let run = Arc::new(AtomicBool::new(false));
        rig.here.running.push((task, run.clone()));
        let at = rig.here.turns.lines.iter().position(|l| l.speaker == Speaker::Human).unwrap();
        assert!(rig.delete_line(at, true).is_err(), "its task runs");
        rig.here.turns.queued.push(task);
        rig.delete_line(at, false).unwrap();
        assert_eq!(rig.here.running[0].0, task - 1);
        assert_eq!(std::mem::take(&mut rig.here.turns.queued), [task - 1]);
        let result = Err("no such agent".to_string());
        let key = rig.here.key;
        rig.handle(Event::Worked { key, run, project: "app".into(), result });
        assert_eq!(rig.here.turns.task(task - 1).map(|task| task.1), Some(turns::Job::Failed));
        assert!(rig.here.running.is_empty());
    }
}
