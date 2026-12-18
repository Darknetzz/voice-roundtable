//! Voice Roundtable in a webview (Tauri).
//!
//! The page in `ui/` draws; this file owns the `Engine`, ticks it and tells the page what
//! changed. The page edits a copy of the settings and sends it back to be applied.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use roundtable::attach;
use roundtable::backup::{self, Held, Parts};
use roundtable::config::{self, Config, Seat};
use roundtable::engine::{Activity, Engine, Key, Mic};
use roundtable::history::Format;
use roundtable::scenario::{self, Scenario};
use roundtable::terminal::{Terminals, Told};
use roundtable::turns::{self, HUMAN, Phase, Speaker, Who};
use roundtable::workspace::{self, Actor};
use roundtable::{appearance, backend, history, plugin};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

/// How often the activity bars are told the level, at most.
const FRAME: Duration = Duration::from_millis(33);

/// Which conversation each window shows, by the window's label.
type Windows = Arc<Mutex<HashMap<String, Key>>>;

/// The engine, and the way to make the pump look at it again.
struct Call {
    engine: Arc<Mutex<Engine>>,
    windows: Windows,
    wake: Sender<()>,
    /// The page has just loaded: send it everything again.
    fresh: Arc<AtomicBool>,
    /// Files picked to import from, kept here until the page says which parts to take: the
    /// page never names a file for the app to read.
    picked: Mutex<Vec<PathBuf>>,
    /// The scenario read from the folder picked last, until the page says who plays whom.
    scenario: Mutex<Option<Scenario>>,
}

impl Call {
    /// The engine, working on the conversation this window shows.
    fn lock(&self, window: &WebviewWindow) -> MutexGuard<'_, Engine> {
        let mut engine = locked(&self.engine);
        let mut windows = locked(&self.windows);
        let key = windows.get(window.label()).copied().unwrap_or_default();
        windows.insert(window.label().to_string(), engine.show(key));
        engine
    }

    /// Do something to the conversation this window shows and have the page hear about it. The
    /// window shows the conversation the engine is working on after: another, if it opened one.
    fn with<T>(&self, window: &WebviewWindow, change: impl FnOnce(&mut Engine) -> T) -> T {
        let mut engine = self.lock(window);
        let out = change(&mut engine);
        locked(&self.windows).insert(window.label().to_string(), engine.here.key);
        drop(engine);
        let _ = self.wake.send(());
        out
    }
}

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything the page shows but the activity bars.
#[derive(Serialize, Clone, PartialEq)]
struct View {
    status: String,
    live: bool,
    mic_on: bool,
    sound_on: bool,
    mic_broken: bool,
    mic_loading: bool,
    /// A model is thinking or speaking.
    busy: bool,
    /// The seat that is, by name.
    holder: Option<&'static str>,
    /// The model that is, as its icon and colour.
    floor: Option<(Option<String>, [u8; 3])>,
    /// Colour the whole message, not only the name.
    whole: bool,
    /// Reply buttons quote the message.
    reply_quote: bool,
    /// Seats' notes are folded.
    fold_notes: bool,
    /// What the page calls the seat whose voice preview is playing.
    previewing: Option<String>,
    /// Who an `@tag` in a message names, lower case, and their colour.
    tags: Vec<(String, [u8; 3])>,
    /// What the models call you, and your colour.
    me: (String, [u8; 3]),
    /// The emoji drawn for you, or nothing for your initials.
    picture: String,
    lines: Vec<Shown>,
    /// What you typed that waits for the reply in progress to end.
    queued: Vec<String>,
    /// The files attached to the message being typed: name, kind and size.
    attached: Vec<(String, &'static str, String)>,
    /// The saved conversations, newest first.
    history: Vec<Listed>,
    /// The models in the conversation on screen, in seating order.
    cast: Vec<Cast>,
    /// Those who left it, and so can come back.
    absent: Vec<Cast>,
    /// The seats in the settings: each can be copied into it as a seat of its own.
    templates: Vec<Cast>,
    /// It holds as many seats as a conversation may.
    full: bool,
    /// Dots in the conversation list for who took part.
    dots: bool,
    /// The conversation list shows the last message and who said it.
    last: bool,
    /// The conversation on screen, once it has been given a file.
    current: Option<u64>,
    /// The instructions for it, which every seat in it is given.
    brief: String,
    /// Character mode: its seats play characters in a scene.
    character: bool,
    /// How its turns run, where it does not follow the settings.
    flow: Option<turns::Flow>,
    /// Every connector, and how it stands in the conversation on screen.
    connectors: Vec<Plug>,
    /// The code projects its seats may read.
    projects: Vec<Shelf>,
    /// Where the file tree and the terminals of those sit in the window.
    layout: config::Workspace,
    /// Terminals are closed when another conversation opens.
    close_terminals: bool,
    /// The ids of the plugins that are on.
    plugins: Vec<String>,
    /// How Git draws diffs and how often it fetches.
    git: config::Git,
    /// When Diagnostics checks.
    diagnostics: config::Diagnostics,
}

/// A project as the page shows it: its name and folder, who does the work handed to it, and
/// the session that work goes on in, if there is one.
#[derive(Serialize, Clone, PartialEq)]
struct Shelf {
    name: String,
    path: String,
    coder: roundtable::project::Coder,
    session: Option<String>,
    fork: bool,
}

/// A connector in the conversation on screen: whether it is on, and each seat with a table for
/// it by name, with whether that seat uses it.
#[derive(Serialize, Clone, PartialEq)]
struct Plug {
    name: String,
    on: bool,
    seats: Vec<(&'static str, bool)>,
}

#[derive(Serialize, Clone, PartialEq)]
struct Listed {
    id: u64,
    title: String,
    /// How long ago it started.
    age: String,
    archived: bool,
    /// The models that spoke in it, and their colours.
    cast: Vec<Cast>,
    /// The title was typed in.
    named: bool,
    /// How long ago its last message was said, short.
    ago: String,
    /// Who said its last message, and the start of it.
    last: Option<(Cast, String)>,
    /// When it last changed, Unix milliseconds: the page marks it unread by this.
    changed: u64,
    /// Its last message is a seat's, to you or everyone.
    from_seat: bool,
    /// Its projects' names.
    projects: Vec<String>,
    /// Character mode: its seats play a scenario's characters.
    character: bool,
    /// Something goes on in it: a reply, seats answering each other, a task.
    working: bool,
    /// It is in the call.
    calling: bool,
    /// Another window shows it.
    elsewhere: bool,
}

/// A model by name, its colour, and its icon: none for one nobody knows.
type Cast = (&'static str, [u8; 3], Option<String>);

#[derive(Serialize, Clone, PartialEq)]
struct Shown {
    /// `me`, `model`, `aside`, `note`, `joined` or `left` for somebody coming or going,
    /// `brief` for new instructions for the conversation, or `tool` for a tool a model used.
    kind: &'static str,
    /// A private message between you and one model.
    locked: bool,
    name: String,
    /// The icon that goes before the name.
    icon: Option<String>,
    colour: Option<[u8; 3]>,
    text: String,
    /// The tag the reply ended on, and its colour.
    to: Option<(String, Option<[u8; 3]>)>,
    /// When it was said, Unix milliseconds: none in files from before lines kept one.
    at: Option<u64>,
    /// The seat a reply to it goes to, by name and tag: one still in the conversation.
    who: Option<(&'static str, String)>,
    /// The seat the line is from, in the conversation or gone: its name opens its settings.
    seat: Option<&'static str>,
    /// For `task`, work handed to a project's code agent: how far it got (`asked`, `running`,
    /// `done`, `failed`, `dropped`). `worked` is what the code agent reported.
    job: Option<turns::Job>,
    /// The project a task or report is about.
    project: Option<String>,
    /// The files attached to it, by name.
    files: Vec<String>,
    /// A failed turn that may be tried again.
    retry: bool,
    /// The reasoning shown before it, when the setting is on.
    thought: Option<String>,
}

/// The view of the conversation the engine is working on, for its window. `elsewhere` are the
/// conversations other windows show.
fn view(engine: &Engine, elsewhere: &[Key]) -> View {
    let config = &engine.config;
    let agent = |who| engine.seat_of(who).map(|seat| seat.icon().to_owned());
    let colour_of = |who| engine.colour_of(who);
    let lines = engine.here.turns.lines.iter().enumerate().map(|(index, line)| {
        let (kind, name, colour) = match line.speaker {
            Speaker::Human => ("me", engine.here.turns.me().to_string(), Some(config.colour)),
            Speaker::Model(who) => ("model", who.name().to_string(), Some(colour_of(who))),
            Speaker::Note | Speaker::Failed(_) => ("note", String::new(), None),
            Speaker::Joined(who) => ("joined", who.name().to_string(), Some(colour_of(who))),
            Speaker::Left(who) => ("left", who.name().to_string(), Some(colour_of(who))),
            Speaker::Brief => ("brief", String::new(), None),
            Speaker::Tool { by, .. } => ("tool", by.name().to_string(), Some(colour_of(by))),
            Speaker::Task { by, .. } if by == HUMAN => ("task", "You".to_string(), Some(config.colour)),
            Speaker::Task { by, .. } => ("task", by.name().to_string(), Some(colour_of(by))),
            Speaker::Worked(_) => {
                let project = engine.here.projects.iter().find(|p| Some(&p.name) == line.project.as_ref());
                ("worked", project.map_or("The code agent", |p| p.coder.name()).to_string(), None)
            }
            Speaker::Aside { from, to } if from == HUMAN => ("me", format!("You → {}", to.name()), Some(config.colour)),
            Speaker::Aside { from, to } if to == HUMAN => {
                ("model", format!("{} → You", from.name()), Some(colour_of(from)))
            }
            Speaker::Aside { from, to } if from == to => {
                ("aside", format!("{} notes", from.name()), Some(colour_of(from)))
            }
            Speaker::Aside { from, to } => {
                ("aside", format!("{} notes for {}", from.name(), to.name()), Some(colour_of(from)))
            }
        };
        let to = line.to.map(|to| (to.tag(), (to != turns::EVERYONE).then(|| colour_of(to))));
        let icon = match line.speaker {
            Speaker::Model(who) | Speaker::Aside { from: who, .. } | Speaker::Tool { by: who, .. } => agent(who),
            Speaker::Task { by, .. } if by != HUMAN => agent(by),
            Speaker::Task { .. } | Speaker::Worked(_) => None,
            Speaker::Human
            | Speaker::Note
            | Speaker::Failed(_)
            | Speaker::Joined(_)
            | Speaker::Left(_)
            | Speaker::Brief => None,
        };
        let locked = matches!(line.speaker, Speaker::Aside { from, to } if from == HUMAN || to == HUMAN);
        let text = match line.speaker {
            Speaker::Failed(who) => format!("{} failed: {}", who.name(), line.text),
            _ => line.text.clone(),
        };
        let who = match line.speaker {
            Speaker::Model(who) | Speaker::Aside { from: who, .. } if who != HUMAN => Some(who),
            _ => None,
        };
        let seat = match line.speaker {
            Speaker::Tool { by: who, .. } | Speaker::Joined(who) | Speaker::Left(who) => Some(who.name()),
            Speaker::Task { by: who, .. } if who != HUMAN => Some(who.name()),
            _ => who.map(|who| who.name()),
        };
        let who = who.filter(|who| engine.here.turns.seats().contains(who)).map(|who| (who.name(), who.tag()));
        let job = match line.speaker {
            Speaker::Task { job, .. } => Some(job),
            _ => None,
        };
        let (project, files) = (line.project.clone(), line.files.clone());
        let retry = engine.here.turns.retryable(index);
        let thought = (config.show_thinking && !line.thought.is_empty()).then(|| line.thought.clone());
        Shown {
            kind,
            locked,
            name,
            icon,
            colour,
            text,
            to,
            at: line.at,
            who,
            seat,
            job,
            project,
            files,
            retry,
            thought,
        }
    });
    let now = history::now();
    let drawn = |seat: &Seat| (seat.who().name(), seat.colour, Some(seat.icon().to_owned()));
    let cast = |who: &[Who]| who.iter().map(|w| (w.name(), colour_of(*w), agent(*w))).collect::<Vec<_>>();
    // Each conversation in the list is drawn with its own seats.
    let listed = |s: &history::Summary| {
        let one = |who: &Who| s.cast.iter().find(|seat| seat.who() == *who).or(config.seat(*who));
        let one = |who: &Who| one(who).map_or((who.name(), [200, 200, 200], None), drawn);
        let sender = |speaker| match speaker {
            Speaker::Model(who) | Speaker::Aside { from: who, .. } if who != HUMAN => one(&who),
            _ => ("You", config.colour, None),
        };
        Listed {
            id: s.id,
            title: s.title.clone(),
            age: history::age(s.id, now),
            archived: s.archived,
            cast: s.who.iter().map(one).collect(),
            named: s.named,
            ago: history::short_age(s.changed, now),
            last: s.last.as_ref().map(|(speaker, text)| (sender(*speaker), text.clone())),
            changed: s.changed,
            from_seat: match s.last {
                Some((Speaker::Model(_), _)) => true,
                Some((Speaker::Aside { to, .. }, _)) => to == HUMAN,
                _ => false,
            },
            projects: s.projects.clone(),
            character: s.character,
            working: engine.going(s.id).0,
            calling: engine.going(s.id).1,
            elsewhere: elsewhere.iter().any(|key| engine.conversation(*key).is_some_and(|c| c.current == Some(s.id))),
        }
    };
    let seated = engine.here.turns.seats();
    let absent: Vec<Who> = engine.here.cast.iter().map(Seat::who).filter(|who| !seated.contains(who)).collect();
    let mut tags: Vec<_> = engine.here.cast.iter().map(|seat| (seat.who().tag(), seat.colour)).collect();
    tags.push((turns::tag(engine.here.turns.me()), config.colour));
    View {
        status: engine.status(),
        live: engine.calling(),
        mic_on: engine.mic_on,
        sound_on: engine.sound(),
        mic_broken: engine.mic == Mic::Broken,
        mic_loading: engine.mic == Mic::Loading,
        busy: engine.here.turns.phase() != Phase::Idle,
        holder: match engine.here.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some(who.name()),
            Phase::Idle => None,
        },
        floor: match engine.here.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some((agent(who), colour_of(who))),
            Phase::Idle => None,
        },
        whole: config.colour_messages,
        reply_quote: config.reply_quote,
        fold_notes: config.fold_notes,
        previewing: engine.previewing.as_ref().map(|(_, key)| key.clone()),
        tags,
        me: (engine.here.turns.me().to_owned(), config.colour),
        picture: config.picture.clone(),
        lines: lines.collect(),
        queued: engine.here.turns.held().into_iter().map(String::from).collect(),
        attached: engine
            .here
            .attached
            .iter()
            .map(|file| (file.name.clone(), file.kind.label(), attach::size(file.bytes.len() as u64)))
            .collect(),
        history: engine.history.iter().map(listed).collect(),
        cast: cast(seated),
        absent: cast(&absent),
        templates: config.seats.iter().filter(|seat| engine.offered(seat)).map(drawn).collect(),
        full: seated.len() >= config.max_seats,
        dots: config.list_dots,
        last: config.list_last,
        current: engine.here.current,
        brief: engine.here.turns.brief().to_string(),
        character: engine.here.character,
        flow: engine.here.flow,
        connectors: engine
            .connected()
            .into_iter()
            .map(|c| Plug {
                name: c.name,
                on: c.on,
                seats: c.seats.into_iter().map(|(who, uses)| (who.name(), uses)).collect(),
            })
            .collect(),
        projects: engine
            .here
            .projects
            .iter()
            .map(|p| Shelf {
                name: p.name.clone(),
                path: p.path.display().to_string(),
                coder: p.coder,
                session: p.session.clone(),
                fork: p.fork,
            })
            .collect(),
        layout: config.workspace,
        close_terminals: config.terminal.close_on_switch,
        plugins: plugin::on(config),
        git: config.git,
        diagnostics: config.diagnostics,
    }
}

/// What the settings window needs besides the settings themselves.
#[derive(Serialize)]
struct Settings {
    config: Config,
    /// The seats of the conversation on screen, which are its own.
    cast: Vec<Seat>,
    /// Those of them a line names: their names stay.
    fixed: Vec<String>,
    /// The voice files there are to choose from.
    voices: Vec<String>,
    /// Names to give a seat at random: for a female voice, then for a male one.
    names: [&'static [&'static str]; 2],
    /// A new seat of each agent, as it comes, and of each server in `providers.toml`.
    agents: Vec<Seat>,
    /// The servers in `providers.toml`, without their keys: a seat may pick one.
    servers: Vec<config::Server>,
    /// The connectors in `connectors.toml`, without their headers' values.
    connectors: Vec<config::Link>,
    max_seats_limit: usize,
    max_name: usize,
    /// What you are called while your name is left empty.
    account: String,
    build: &'static str,
    /// When the exe was built, in Unix seconds.
    built: &'static str,
    max_reply_cap: u32,
    zoom: (u32, u32),
    /// The font families installed in Windows, to pick from.
    fonts: Vec<String>,
    /// The ranges of the Appearance page: message size, code size, line spacing, message width.
    look: [(u32, u32); 4],
    /// Every plugin built into the app, to turn on or off.
    plugins: Vec<plugin::Listed>,
}

/// Text and controls at the size in the settings.
fn zoom(app: &AppHandle, percent: u32) {
    for window in app.webview_windows().values() {
        let _ = window.set_zoom(percent as f64 / 100.0);
    }
}

/// What a window was last sent, and the watch on its projects' folders.
#[derive(Default)]
struct Sent {
    view: Option<View>,
    bars: Option<Activity>,
    watched: Vec<PathBuf>,
    watch: Option<workspace::Watch>,
}

/// The conversations shown in windows other than this one.
fn elsewhere(windows: &HashMap<String, Key>, label: &str) -> Vec<Key> {
    windows.iter().filter(|(other, _)| *other != label).map(|(_, key)| *key).collect()
}

/// Say in a window's conversation which of its projects' folders are not watched, so a file
/// tree that stops following the disk is no surprise.
fn unwatched(engine: &Mutex<Engine>, windows: &Windows, label: &str, watch: &anyhow::Result<workspace::Watch>) {
    let notes: Vec<String> = match watch {
        Ok(watch) => watch
            .missed
            .iter()
            .map(|(folder, why)| format!("Changes in {} are not followed: {why}", folder.display()))
            .collect(),
        Err(e) => vec![format!("Changes to the projects' files are not followed: {e:#}")],
    };
    if notes.is_empty() {
        return;
    }
    let mut engine = locked(engine);
    let Some(key) = locked(windows).get(label).copied() else { return };
    engine.show(key);
    notes.iter().for_each(|note| engine.here.turns.note(note));
}

/// Ticks the engine whenever something happened, and while the bars move, and sends the page
/// what changed: `state` for the view, `level` for the activity bars (the loudness at the mic
/// or the speaker).
fn pump(app: AppHandle, engine: Arc<Mutex<Engine>>, windows: Windows, woken: Receiver<()>, fresh: Arc<AtomicBool>) {
    let mut sent: HashMap<String, Sent> = HashMap::new();
    let (mut meter, mut metered) = (0.0, Instant::now());
    let mut wait = FRAME;
    loop {
        if woken.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        while woken.try_recv().is_ok() {}
        if fresh.swap(false, Ordering::Relaxed) {
            sent.values_mut().for_each(|s| (s.view, s.bars) = (None, None));
        }
        let (frames, quiet, mut moving) = {
            let mut engine = locked(&engine);
            let mut windows = locked(&windows);
            let shown: Vec<Key> = windows.values().copied().collect();
            let quiet = engine.tick(&shown);
            // The meter falls a step a frame: a burst of events must not make it fall faster.
            if metered.elapsed() >= FRAME {
                meter = engine.meter(meter);
                metered = Instant::now();
            }
            let labels: Vec<String> = windows.keys().cloned().collect();
            let mut frames = Vec::new();
            for label in labels {
                let key = engine.show(windows[&label]);
                windows.insert(label.clone(), key);
                let activity = engine.activity(meter);
                let view = view(&engine, &elsewhere(&windows, &label));
                frames.push((label, view, activity, engine.here.projects.clone()));
            }
            (frames, quiet, engine.mic_open())
        };
        sent.retain(|label, _| frames.iter().any(|(shown, ..)| shown == label));
        for (label, view, activity, projects) in frames {
            moving |= activity.moving;
            let was = sent.entry(label.clone()).or_default();
            let folders: Vec<PathBuf> = projects.iter().map(|p| p.path.clone()).collect();
            if folders != was.watched {
                let (page, to) = (app.clone(), label.clone());
                // The page hears which folders changed, each by its project's place and a path in it.
                let watch = workspace::watch(&projects, move |changes| drop(page.emit_to(&to, "files", changes)));
                unwatched(&engine, &windows, &label, &watch);
                (was.watched, was.watch) = (folders, watch.ok());
            }
            if was.view.as_ref() != Some(&view) {
                let _ = app.emit_to(&label, "state", &view);
                was.view = Some(view);
            }
            if was.bars != Some(activity) {
                let _ = app.emit_to(&label, "level", activity);
                was.bars = Some(activity);
            }
        }
        wait = if moving { FRAME } else { quiet.unwrap_or(Duration::from_secs(1)) };
    }
}

#[tauri::command]
fn state(window: WebviewWindow, call: State<Call>) -> View {
    call.fresh.store(true, Ordering::Relaxed);
    let engine = call.lock(&window);
    view(&engine, &elsewhere(&locked(&call.windows), window.label()))
}

#[tauri::command]
fn start_call(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::start_call)
}

#[tauri::command]
fn end_call(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::end_call)
}

#[tauri::command]
fn set_mic(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_mic(on))
}

#[tauri::command]
fn set_sound(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_sound(on))
}

#[tauri::command]
fn cut(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::cut)
}

#[tauri::command]
fn say(window: WebviewWindow, call: State<Call>, text: String) {
    call.with(&window, |engine| engine.say(&text))
}

/// Pick files to attach to the message being typed. What cannot be attached is said in a note.
#[tauri::command(async)]
fn attach_pick(window: WebviewWindow) {
    let picked = dialog(&window)
        .set_title("Attach")
        .add_filter("Images, text and PDFs", &["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "md", "csv", "json"])
        .add_filter("All files", &["*"])
        .pick_files()
        .unwrap_or_default();
    let call = window.state::<Call>();
    for path in picked {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let taken = std::fs::read(&path).map_err(anyhow::Error::from).and_then(|bytes| attach::upload(&name, bytes));
        call.with(&window, |engine| {
            if let Err(why) = taken.map_err(|e| format!("{e:#}")).and_then(|upload| engine.attach(upload)) {
                engine.here.turns.note(&format!("Not attached: {why}"));
            }
        });
    }
}

/// Attach a pasted or dropped file: its bytes are the body, its name the `name` header.
#[tauri::command]
fn attach_bytes(window: WebviewWindow, call: State<Call>, request: tauri::ipc::Request) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("no file".into());
    };
    let name = request.headers().get("name").and_then(|v| v.to_str().ok()).unwrap_or("pasted");
    let name = percent_decoded(name);
    let upload = attach::upload(&name, bytes.clone()).map_err(|e| format!("{e:#}"))?;
    call.with(&window, |engine| engine.attach(upload))
}

/// A header value the page wrote with `encodeURIComponent`.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Take a file off the message being typed.
#[tauri::command]
fn unattach(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| {
        if index < engine.here.attached.len() {
            engine.here.attached.remove(index);
        }
    })
}

/// Open a file attached in the conversation on screen. Images and PDFs open in their viewer;
/// anything else is shown in Explorer, so a file named `.bat` is never run.
#[tauri::command]
fn open_file(window: WebviewWindow, app: AppHandle, name: String) -> Result<(), String> {
    let path = app.state::<Call>().lock(&window).file_path(&name).ok_or("that file is gone")?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = std::fs::read(&path).ok().and_then(|bytes| attach::kind_of(&bytes));
    let viewable = match kind {
        Some(attach::Kind::Image(_)) => ["png", "jpg", "jpeg", "gif", "webp"].contains(&ext.as_str()),
        Some(attach::Kind::Pdf) => ext == "pdf",
        _ => false,
    };
    if viewable {
        app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
    } else {
        app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
    }
}

/// The bytes of a picture attached in the conversation on screen, to be shown in the page:
/// an image by its first bytes, or an SVG drawing. Anything else is refused.
#[tauri::command]
fn picture(window: WebviewWindow, call: State<Call>, name: String) -> Result<tauri::ipc::Response, String> {
    let path = call.lock(&window).file_path(&name).ok_or("that file is gone")?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    match attach::kind_of(&bytes) {
        Some(attach::Kind::Image(_)) => Ok(tauri::ipc::Response::new(bytes)),
        Some(attach::Kind::Text) if attach::is_svg(&bytes) => Ok(tauri::ipc::Response::new(bytes)),
        _ => Err("not a picture".into()),
    }
}

/// Write to some seats alone, each its own copy. With `answer` each is asked to answer, privately.
#[tauri::command]
fn tell(window: WebviewWindow, call: State<Call>, names: Vec<String>, text: String, answer: bool) {
    call.with(&window, |engine| engine.tell(&names, &text, answer))
}

/// Send a waiting message now, cutting off whoever has the floor.
#[tauri::command]
fn send_now(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| engine.send_now(index))
}

/// Try a failed turn again, by its line.
#[tauri::command]
fn retry(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| engine.retry(index))
}

/// Take a waiting message back into the message box: returns its text, its files are attached.
#[tauri::command]
fn unqueue(window: WebviewWindow, call: State<Call>, index: usize) -> Option<String> {
    call.with(&window, |engine| engine.recall(index))
}

/// Start afresh. A call that is running carries on in the new conversation.
#[tauri::command]
fn new_conversation(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::new_listed)
}

/// Start afresh with the seats and instructions of conversation `id`.
#[tauri::command]
fn new_like(window: WebviewWindow, call: State<Call>, id: u64) {
    call.with(&window, |engine| engine.new_like(id))
}

/// Show a saved conversation. Any call ends: resuming it takes Start call.
#[tauri::command]
fn open_conversation(window: WebviewWindow, call: State<Call>, id: u64) {
    if !raise(&window, &call, id) {
        call.with(&window, |engine| engine.open(id))
    }
}

/// Bring forward the window that shows conversation `id`, if one does. False if none does.
fn raise(window: &WebviewWindow, call: &Call, id: u64) -> bool {
    let engine = locked(&call.engine);
    let windows = locked(&call.windows);
    let shows = |key: &Key| engine.conversation(*key).is_some_and(|c| c.current == Some(id));
    let Some(label) = windows.iter().find(|(_, key)| shows(key)).map(|(label, _)| label.clone()) else {
        return false;
    };
    if let Some(other) = window.get_webview_window(&label) {
        let _ = other.unminimize();
        let _ = other.set_focus();
    }
    true
}

/// Show conversation `id` in a window of its own, or with none a new conversation. One shown
/// already brings its window forward. Async: a window made on the main thread would wait on
/// it forever (Windows).
#[tauri::command(async)]
fn open_window(window: WebviewWindow, call: State<Call>, id: Option<u64>) -> Result<(), String> {
    if id.is_some_and(|id| raise(&window, &call, id)) {
        return Ok(());
    }
    let (label, appearance, size) = {
        let mut engine = locked(&call.engine);
        let key = engine.open_aside(id);
        // Shown before the engine is let go, or the next tick would close it as idle.
        let label = format!("conv-{key}");
        locked(&call.windows).insert(label.clone(), key);
        (label, engine.config.appearance.clone(), engine.config.zoom)
    };
    let made = make_window(window.app_handle(), &label, &appearance).map_err(|e| format!("{e:#}"));
    if made.is_err() {
        locked(&call.windows).remove(&label);
    }
    zoom(window.app_handle(), size);
    let _ = call.wake.send(());
    made
}

/// A window from the one in `tauri.conf.json`, drawn in the theme from the start, not dark
/// first: the page reads it as it loads.
fn make_window(app: &AppHandle, label: &str, appearance: &appearance::Appearance) -> anyhow::Result<()> {
    let mut made =
        app.config().app.windows.first().ok_or_else(|| anyhow::anyhow!("no window in tauri.conf.json"))?.clone();
    made.label = label.to_string();
    let look = format!("window.appearanceAtStart = {};", serde_json::to_string(appearance)?);
    tauri::WebviewWindowBuilder::from_config(app, &made)?.initialization_script(&look).build()?;
    Ok(())
}

#[tauri::command]
fn delete_conversation(window: WebviewWindow, call: State<Call>, id: u64) {
    call.with(&window, |engine| engine.delete(id))
}

/// Move a conversation out of the main list, or back into it.
#[tauri::command]
fn archive_conversation(window: WebviewWindow, call: State<Call>, id: u64, archived: bool) {
    call.with(&window, |engine| engine.archive(id, archived))
}

/// Give a conversation a title. An empty one gives it back the title it had by itself.
#[tauri::command]
fn rename_conversation(window: WebviewWindow, call: State<Call>, id: u64, title: String) {
    call.with(&window, |engine| engine.rename(id, &title))
}

/// A file dialog over the window that asked for it.
fn dialog(window: &WebviewWindow) -> rfd::FileDialog {
    rfd::FileDialog::new().set_parent(window)
}

/// Show what was exported in Explorer, or say in the window why it was not.
fn exported(window: &WebviewWindow, done: anyhow::Result<PathBuf>) {
    match done {
        Ok(path) => drop(window.opener().reveal_item_in_dir(path)),
        Err(e) => window.state::<Call>().with(window, |engine| engine.here.turns.note(&format!("Not exported: {e:#}"))),
    }
}

/// A path in `dir` like `name` that is not taken yet: `name (2).ext` and on if it is.
fn untaken(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem, format!(".{ext}")),
        None => (name, String::new()),
    };
    let mut path = dir.join(name);
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{stem} ({n}){ext}"));
    }
    path
}

/// The Downloads folder, where exports go when they do not ask.
fn downloads(app: &AppHandle) -> anyhow::Result<PathBuf> {
    app.path().download_dir().map_err(|_| anyhow::anyhow!("no Downloads folder"))
}

/// Save a conversation to a file you pick, or to Downloads. Not on the main thread: the dialog waits.
#[tauri::command(async)]
fn export_conversation(window: WebviewWindow, id: u64, format: Format) {
    let call = window.state::<Call>();
    let (folder, name, me, ask) = {
        let engine = call.lock(&window);
        let listed = engine.history.iter().find(|s| s.id == id);
        let name = listed.map(|s| history::export_name(s, format));
        (engine.folder(), name, engine.here.turns.me().to_owned(), engine.config.ask_where)
    };
    let Some(name) = name else { return };
    if !ask {
        let to = downloads(window.app_handle()).map(|dir| untaken(&dir, &name));
        return exported(&window, to.and_then(|to| history::export(&folder, id, &to, format, &me).map(|()| to)));
    }
    let picked = dialog(&window).set_file_name(name).add_filter(format.label(), &[format.ext()]).save_file();
    if let Some(to) = picked {
        exported(&window, history::export(&folder, id, &to, format, &me).map(|()| to));
    }
}

/// A conversation as it is exported, for the page to put on the clipboard.
#[tauri::command]
fn export_text(window: WebviewWindow, call: State<Call>, id: u64, format: Format) -> Result<String, String> {
    let engine = call.lock(&window);
    history::export_text(&engine.folder(), id, format, engine.here.turns.me()).map_err(|e| format!("{e:#}"))
}

/// Save every conversation into a folder or a zip file you pick, or into a new one in
/// Downloads, one file each. With more than conversations picked, everything goes into one
/// backup zip. `ask` and `zip` come from the settings window, which may not have saved them yet.
#[tauri::command(async)]
fn export_all(window: WebviewWindow, format: Format, ask: bool, zip: bool, parts: Parts) {
    let call = window.state::<Call>();
    let (folder, me, config) = {
        let engine = call.lock(&window);
        (engine.folder(), engine.here.turns.me().to_owned(), engine.config.clone())
    };
    let backup = !parts.conversations_only();
    let zip = zip || backup;
    let name = match backup {
        true => format!("Roundtable backup {}", history::today()),
        false => format!("Roundtable conversations {}", history::today()),
    };
    let to = match (ask, zip) {
        (true, true) => dialog(&window).set_file_name(format!("{name}.zip")).add_filter("Zip", &["zip"]).save_file(),
        (true, false) => dialog(&window).set_title("Export all conversations to").pick_folder(),
        (false, _) => {
            let made = downloads(window.app_handle()).and_then(|dir| match zip {
                true => Ok(untaken(&dir, &format!("{name}.zip"))),
                false => {
                    let into = untaken(&dir, &name);
                    std::fs::create_dir(&into).map(|()| into).map_err(Into::into)
                }
            });
            match made {
                Ok(to) => Some(to),
                Err(e) => return exported(&window, Err(e)),
            }
        }
    };
    let Some(to) = to else { return };
    let done = match (backup, zip) {
        (true, _) => backup::write(&config, &folder, &to, parts, format, &me),
        (false, true) => history::export_zip(&folder, &to, format, &me),
        (false, false) => history::export_all(&folder, &to, format, &me),
    };
    exported(&window, done.map(|_| to));
}

/// Pick a folder for the seats of the conversation on screen to read. The page never names one.
#[tauri::command(async)]
fn add_project(window: WebviewWindow) {
    let Some(folder) = dialog(&window).set_title("A project the seats may read").pick_folder() else { return };
    window.state::<Call>().with(&window, |engine| engine.add_project(&folder));
}

/// Let the task at this line of the conversation on screen run.
#[tauri::command]
fn run_task(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| engine.run_task(index))
}

/// Do not run the task at this line, or stop it.
#[tauri::command]
fn drop_task(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| engine.drop_task(index))
}

/// Hand work to a project's code agent yourself.
#[tauri::command]
fn hand_task(window: WebviewWindow, call: State<Call>, project: String, text: String) {
    call.with(&window, |engine| engine.hand(&project, &text))
}

/// Who does the work handed to a project.
#[tauri::command]
fn set_coder(window: WebviewWindow, call: State<Call>, project: String, coder: roundtable::project::Coder) {
    call.with(&window, |engine| engine.set_coder(&project, coder))
}

/// The Claude Code sessions of a project's folder, newest first: its id, what was first asked
/// in it, and when it last changed.
#[tauri::command]
fn project_sessions(window: WebviewWindow, call: State<Call>, project: String) -> Vec<roundtable::project::Session> {
    call.lock(&window).sessions_of(&project)
}

/// The session work handed to a project goes on in, none for a new one; `fork` branches off it.
#[tauri::command]
fn tie_session(window: WebviewWindow, call: State<Call>, project: String, session: Option<String>, fork: bool) {
    call.with(&window, |engine| engine.tie(&project, session, fork))
}

/// Stop the seats of the conversation on screen reading a project.
#[tauri::command]
fn remove_project(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.remove_project(&name))
}

/// The projects of the conversation on screen, to work on without holding the engine.
fn projects_of(call: &Call, window: &WebviewWindow) -> Vec<roundtable::project::Project> {
    call.lock(window).here.projects.clone()
}

/// An error as the page shows it.
fn said<T>(done: anyhow::Result<T>) -> Result<T, String> {
    done.map_err(|e| format!("{e:#}"))
}

/// What is in a folder of a project: the project by its place in the list, the folder by its
/// path inside it. The page never names a path of the disk, here or in the commands below.
#[tauri::command(async)]
fn ws_list(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
) -> Result<Vec<workspace::Entry>, String> {
    said(workspace::list(&projects_of(&call, &window), Actor::User, project, &path))
}

/// A file's text, for the editor.
#[tauri::command(async)]
fn ws_read(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
) -> Result<workspace::Opened, String> {
    said(workspace::read(&projects_of(&call, &window), Actor::User, project, &path))
}

/// What a file is like on disk now, to tell whether one that is open changed.
#[tauri::command(async)]
fn ws_stamp(window: WebviewWindow, call: State<'_, Call>, project: usize, path: String) -> Result<String, String> {
    said(workspace::stamp_of(&projects_of(&call, &window), Actor::User, project, &path))
}

/// Save a file: only if it is as it was when read (`since`), unless `force`.
#[tauri::command(async)]
fn ws_write(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
    text: String,
    since: Option<String>,
    force: bool,
) -> Result<workspace::Saved, String> {
    said(workspace::write(&projects_of(&call, &window), Actor::User, project, &path, &text, since.as_deref(), force))
}

/// Make an empty file, or a folder.
#[tauri::command(async)]
fn ws_create(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
    dir: bool,
) -> Result<(), String> {
    said(workspace::create(&projects_of(&call, &window), Actor::User, project, &path, dir))
}

#[tauri::command(async)]
fn ws_rename(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
    to: String,
) -> Result<(), String> {
    said(workspace::rename(&projects_of(&call, &window), Actor::User, project, &path, &to))
}

/// Move a file or folder to the recycle bin.
#[tauri::command(async)]
fn ws_delete(window: WebviewWindow, call: State<'_, Call>, project: usize, path: String) -> Result<(), String> {
    said(workspace::delete(&projects_of(&call, &window), Actor::User, project, &path))
}

/// Open a terminal in a folder of a project, the size the page has room for, and say its
/// number. What it prints reaches the page as `term` events, base64, and its end as `term-exit`.
/// It starts nowhere but inside a project: the folder goes through the workspace's check.
#[tauri::command(async)]
fn term_open(
    window: WebviewWindow,
    call: State<'_, Call>,
    terminals: State<'_, Terminals>,
    project: usize,
    path: String,
    cols: u16,
    rows: u16,
) -> Result<u32, String> {
    let (projects, settings) = {
        let engine = call.lock(&window);
        (engine.here.projects.clone(), engine.config.terminal.clone())
    };
    let folder = said(workspace::folder(&projects, Actor::User, project, &path))?;
    // What it prints goes to the window that opened it alone, and it ends with that window.
    let (app, label) = (window.app_handle().clone(), window.label().to_string());
    let to = label.clone();
    let id = said(terminals.open(&settings, &folder, cols, rows, move |id, told| {
        let _ = match told {
            Told::Printed(bytes) => app.emit_to(&to, "term", (id, backend::base64(&bytes))),
            Told::Ended => app.emit_to(&to, "term-exit", id),
        };
    }))?;
    locked(&window.state::<Owners>().0).push((id, label));
    Ok(id)
}

/// The terminals open, each with the label of the window it is in.
#[derive(Default)]
struct Owners(Mutex<Vec<(u32, String)>>);

/// What was typed in a terminal.
#[tauri::command]
fn term_write(terminals: State<Terminals>, id: u32, data: String) -> Result<(), String> {
    said(terminals.write(id, data.as_bytes()))
}

#[tauri::command]
fn term_resize(terminals: State<Terminals>, id: u32, cols: u16, rows: u16) {
    terminals.resize(id, cols, rows)
}

/// Close a terminal and stop what runs in it.
#[tauri::command]
fn term_close(terminals: State<Terminals>, id: u32) {
    terminals.close(id)
}

/// Have a plugin that is on do something for the user (`Plugin::command`), with the projects of
/// the conversation on screen. The lock is not held meanwhile: git may take a while to push.
#[tauri::command(async)]
fn plugin(
    window: WebviewWindow,
    call: State<'_, Call>,
    id: String,
    name: String,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let (projects, on, config) = {
        let engine = call.lock(&window);
        (engine.here.projects.clone(), plugin::on(&engine.config), engine.config.clone())
    };
    let plugin = plugin::by_id(&id).filter(|_| on.contains(&id)).ok_or_else(|| format!("the {id} plugin is off"))?;
    said(plugin.command(&config, &projects, &name, args))
}

/// How many files open in the editor hold changes that are not saved. While there are any,
/// closing the window asks the page first.
#[derive(Default)]
struct Unsaved(Mutex<HashMap<String, usize>>);

#[tauri::command]
fn ws_unsaved(window: WebviewWindow, unsaved: State<Unsaved>, count: usize) {
    locked(&unsaved.0).insert(window.label().to_string(), count);
}

/// Close the window that asks: its page calls this once it has asked about unsaved files. The
/// app ends with the last window.
#[tauri::command]
fn quit(window: WebviewWindow) {
    let _ = window.destroy();
}

/// Pick files to import from, and say what they hold. None when nothing was picked.
#[tauri::command(async)]
fn import_pick(window: WebviewWindow) -> Option<Held> {
    let picked = dialog(&window).set_title("Import").add_filter("Exports", &["json", "zip"]).pick_files()?;
    let held = backup::peek(&picked);
    *window.state::<Call>().picked.lock().unwrap_or_else(PoisonError::into_inner) = picked;
    Some(held)
}

/// Take the parts ticked from the files picked last, and say in a line what was added.
#[tauri::command(async)]
fn import_take(window: WebviewWindow, parts: Parts) -> Result<String, String> {
    let call = window.state::<Call>();
    let paths = std::mem::take(&mut *call.picked.lock().unwrap_or_else(PoisonError::into_inner));
    if paths.is_empty() {
        return Err("no files picked".into());
    }
    let (config, folder) = {
        let engine = call.lock(&window);
        (engine.config.clone(), engine.folder())
    };
    // What was taken before a part failed is there all the same: look at it again either way.
    let mut taken = backup::take(&config, &folder, &paths, parts).map_err(|e| {
        call.with(&window, |engine| engine.restored(None));
        format!("{e:#}")
    })?;
    let changed = taken.config.take();
    call.with(&window, |engine| engine.restored(changed));
    Ok(taken.line())
}

/// What the page is shown of a scenario before it is imported: names, each with its file's
/// first paragraph for hover help.
#[derive(Serialize)]
struct Peek {
    title: String,
    summary: String,
    characters: Vec<(String, String)>,
    modifiers: Vec<(String, String)>,
    opening: bool,
}

/// The folder of the app's own scenarios, beside the conversations.
fn library(call: &Call) -> PathBuf {
    locked(&call.engine).config.path("scenarios".as_ref())
}

fn shown(e: anyhow::Error) -> String {
    format!("{e:#}")
}

/// The app's scenarios, by title.
#[tauri::command(async)]
fn scenarios(call: State<Call>) -> Vec<scenario::Entry> {
    scenario::list(&library(&call))
}

/// One of the app's scenarios, whole, for its settings page.
#[tauri::command(async)]
fn scenario_get(call: State<Call>, id: String) -> Result<Scenario, String> {
    scenario::load(&library(&call), &id).map_err(shown)
}

/// Save one of the app's scenarios as the settings page has it.
#[tauri::command(async)]
fn scenario_save(call: State<Call>, id: String, scenario: Scenario) -> Result<(), String> {
    scenario::save(&library(&call), &id, &scenario).map_err(shown)
}

/// A new scenario with one character to fill in. Gives back its id.
#[tauri::command(async)]
fn scenario_new(call: State<Call>, title: String) -> Result<String, String> {
    scenario::create(&library(&call), &title).map_err(shown)
}

/// A copy of a scenario. Gives back its id.
#[tauri::command(async)]
fn scenario_copy(call: State<Call>, id: String) -> Result<String, String> {
    scenario::copy(&library(&call), &id).map_err(shown)
}

/// Move a scenario to the recycle bin.
#[tauri::command(async)]
fn scenario_delete(call: State<Call>, id: String) -> Result<(), String> {
    scenario::delete(&library(&call), &id).map_err(shown)
}

/// Pick a scenario's folder and copy it among the app's. Gives back its id, None when nothing
/// was picked.
#[tauri::command(async)]
fn scenario_import(window: WebviewWindow) -> Result<Option<String>, String> {
    let Some(folder) = dialog(&window).set_title("A scenario's folder").pick_folder() else { return Ok(None) };
    scenario::import(&library(&window.state::<Call>()), &folder).map(Some).map_err(shown)
}

/// Read one of the app's scenarios to start, and say what it holds.
#[tauri::command(async)]
fn scenario_open(window: WebviewWindow, id: String) -> Result<Peek, String> {
    let call = window.state::<Call>();
    let read = scenario::load(&library(&call), &id).map_err(shown)?;
    let peek = Peek {
        title: read.title.clone(),
        summary: read.summary.clone(),
        characters: read.characters.iter().map(|(name, text)| (name.clone(), scenario::gist(text))).collect(),
        modifiers: read.modifiers.iter().map(|(name, text)| (name.clone(), scenario::gist(text))).collect(),
        opening: !read.opening.is_empty(),
    };
    *call.scenario.lock().unwrap_or_else(PoisonError::into_inner) = Some(read);
    Ok(peek)
}

/// Start a conversation from the scenario picked last, each character played by the agent at
/// its place in `agents`. Gives back its opening, for the message box.
#[tauri::command]
fn scenario_take(
    window: WebviewWindow,
    call: State<Call>,
    agents: Vec<String>,
    modifiers: Vec<usize>,
) -> Result<String, String> {
    let taken = call.scenario.lock().unwrap_or_else(PoisonError::into_inner).take();
    let read = taken.ok_or("no scenario picked")?;
    call.with(&window, |engine| engine.scenario(&read, &agents, &modifiers));
    Ok(read.opening)
}

/// Give the conversation on screen a seat of its own, copied from one in the settings.
#[tauri::command]
fn add_seat(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.add(&name))
}

/// Change the seats of the conversation on screen. Returns their names as they now are.
#[tauri::command]
fn edit_seats(window: WebviewWindow, call: State<Call>, seats: Vec<Seat>) -> Vec<String> {
    call.with(&window, |engine| engine.edit(seats))
}

/// Seat those in the conversation on screen in this order.
#[tauri::command]
fn order_seats(window: WebviewWindow, call: State<Call>, names: Vec<String>) {
    call.with(&window, |engine| engine.order(&names))
}

/// Bring back somebody who left the conversation on screen.
#[tauri::command]
fn join_conversation(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.join(&name))
}

/// Take a seat out of the conversation on screen.
#[tauri::command]
fn leave_conversation(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.leave(&name))
}

/// Set the instructions for the conversation on screen.
#[tauri::command]
fn set_brief(window: WebviewWindow, call: State<Call>, text: String) {
    call.with(&window, |engine| engine.brief(&text))
}

/// Turn character mode on or off for the conversation on screen.
#[tauri::command]
fn set_character(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_character(on))
}

/// Give the conversation on screen its own way of running turns, or (none) the settings' again.
#[tauri::command]
fn set_flow(window: WebviewWindow, call: State<Call>, flow: Option<turns::Flow>) {
    call.with(&window, |engine| engine.set_flow(flow))
}

/// The snippets, for the message box's menu.
#[tauri::command]
fn snippets(window: WebviewWindow, call: State<Call>) -> Vec<config::Snippet> {
    call.lock(&window).config.snippets.clone()
}

#[tauri::command]
fn settings(window: WebviewWindow, call: State<Call>) -> Settings {
    let engine = call.lock(&window);
    let config = engine.config.clone();
    let named = engine.here.cast.iter().filter(|seat| engine.here.turns.names(seat.who()));
    Settings {
        cast: engine.here.cast.clone(),
        fixed: named.map(|seat| seat.name.clone()).collect(),
        voices: config.voices(),
        names: [config::FEMALE_NAMES, config::MALE_NAMES],
        agents: engine.fresh_seats(),
        servers: engine.servers(),
        connectors: engine.links(),
        max_seats_limit: config::MAX_SEATS_LIMIT,
        max_name: config::MAX_NAME_CHARS,
        account: Config { name: String::new(), ..config.clone() }.me(),
        build: roundtable::BUILD,
        built: env!("BUILD_TIME"),
        max_reply_cap: config::MAX_REPLY_CAP,
        zoom: (*config::ZOOM.start(), *config::ZOOM.end()),
        fonts: appearance::fonts(),
        look: [appearance::MESSAGE_SIZE, appearance::CODE_SIZE, appearance::LINE_SPACING, appearance::MESSAGE_WIDTH]
            .map(|range| (*range.start(), *range.end())),
        plugins: plugin::listed(),
        config,
    }
}

/// Write the servers to `providers.toml`. Their keys are sent only to be written, never back.
#[tauri::command]
fn save_servers(window: WebviewWindow, call: State<Call>, servers: Vec<config::Server>) -> Result<(), String> {
    call.with(&window, |engine| engine.save_servers(&servers))
}

/// The models offered by the server a seat (as drafted on the page) talks to. The lock is not
/// held while the server is asked.
#[tauri::command(async)]
fn list_models(call: State<'_, Call>, seat: Seat) -> Result<Vec<String>, String> {
    let provider = locked(&call.engine).server_of(&seat).ok_or("no server for this seat in providers.toml")?;
    models_of(provider)
}

/// The models of a server as it is on its page, saved or not: also how its connection is tested.
#[tauri::command(async)]
fn server_models(call: State<'_, Call>, server: config::Server) -> Result<Vec<String>, String> {
    let provider = locked(&call.engine).server_draft(&server);
    models_of(provider)
}

fn models_of(provider: config::Provider) -> Result<Vec<String>, String> {
    let provider = provider.expanded().map_err(|e| format!("{e:#}"))?;
    roundtable::api::models(&provider, std::time::Duration::from_secs(10)).map_err(|e| format!("{e:#}"))
}

/// Write the connectors to `connectors.toml`. Header values are sent only to be written, never
/// back.
#[tauri::command]
fn save_connectors(window: WebviewWindow, call: State<Call>, connectors: Vec<config::Link>) -> Result<(), String> {
    call.with(&window, |engine| engine.save_connectors(&connectors))
}

/// Turn these connectors on in the conversation on screen, and the others off.
#[tauri::command]
fn set_connectors(window: WebviewWindow, call: State<Call>, on: Vec<String>) {
    call.with(&window, |engine| engine.set_connectors(&on))
}

/// What asking a connector's server for its tools found.
#[derive(Serialize)]
struct Probed {
    /// Every tool the server has, with what it says of it. Empty if nobody reached it.
    tools: Vec<(String, String)>,
    /// Each seat's or agent's table (empty for a connector with none), and why the server
    /// could not be asked with its headers, if it could not.
    tables: Vec<(String, Option<String>)>,
}

/// The tools of a connector as it is on its page, saved or not, asked for with the headers of
/// each of its tables: also how its connection is tested. The lock is not held meanwhile.
#[tauri::command(async)]
fn connector_tools(call: State<'_, Call>, connector: config::Link) -> Result<Probed, String> {
    let url = connector.url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("it needs an address starting with http:// or https://".into());
    }
    let drafts = locked(&call.engine).link_draft(&connector);
    let mut probed = Probed { tools: Vec::new(), tables: Vec::new() };
    for (table, mcp) in drafts {
        let asked = mcp
            .expanded()
            .and_then(|mcp| roundtable::mcp::Session::open(&mcp, std::time::Duration::from_secs(10))?.offered());
        match asked {
            Ok(tools) => {
                if probed.tools.is_empty() {
                    probed.tools = tools.into_iter().map(|tool| (tool.name, tool.description)).collect();
                }
                probed.tables.push((table, None));
            }
            Err(e) => probed.tables.push((table, Some(format!("{e:#}")))),
        }
    }
    Ok(probed)
}

/// The settings as shipped, for the Defaults button. Nothing is applied.
#[tauri::command]
fn default_settings() -> Config {
    Config::default()
}

/// What became of settings that were applied.
#[derive(Serialize)]
struct Applied {
    /// False if they could not be written to `roundtable.toml`.
    saved: bool,
    /// Each seat's name as it is now: a name that was taken has been given a number.
    names: Vec<String>,
}

/// Put edited settings into effect and write them to `roundtable.toml`.
#[tauri::command]
fn apply_settings(
    window: WebviewWindow,
    app: AppHandle,
    call: State<Call>,
    mut config: Config,
) -> Result<Applied, String> {
    config.zoom = config.zoom.clamp(*config::ZOOM.start(), *config::ZOOM.end());
    config.volume = config.volume.min(100);
    zoom(&app, config.zoom);
    // The other windows look the same at once; this one's page has done it already.
    for (label, other) in app.webview_windows() {
        if label != window.label() {
            let _ = other.emit_to(&label, "look", &config.appearance);
        }
    }
    Ok(call.with(&window, |engine| {
        // The page never sees the folder the settings live in.
        config.base = engine.config.base.clone();
        let saved = engine.apply(config);
        Applied { saved, names: engine.config.seats.iter().map(|seat| seat.name.clone()).collect() }
    }))
}

/// Volume is heard while the slider moves, before the change is saved.
#[tauri::command]
fn set_volume(window: WebviewWindow, call: State<Call>, percent: u32) {
    call.lock(&window).set_volume(percent.min(100))
}

/// Play a sample of a voice as set up in the settings window.
#[tauri::command]
fn preview(window: WebviewWindow, call: State<Call>, key: String, voice: Seat) {
    call.with(&window, |engine| engine.preview(key, voice))
}

#[tauri::command]
fn hush(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::hush)
}

/// What the agent at this place in the settings would be told with these settings, as asked
/// when you name nobody, in a call with every agent offered under Add a seat. No
/// conversation's instructions: it is in none.
#[tauri::command]
fn told(window: WebviewWindow, call: State<Call>, seat: usize, mut config: Config) -> Result<String, String> {
    config.tidy();
    let seat = config.seats.get(seat).ok_or("no such seat")?;
    let who = seat.who();
    let others: Vec<Who> = config.enabled().into_iter().filter(|w| *w != who).collect();
    let engine = call.lock(&window);
    Ok(backend::system_prompt(
        who,
        &config.me(),
        &others,
        false,
        config.until_tagged,
        &config.reply_language,
        &config.about,
        &engine.connectors_new(seat),
        &[],
        "",
        &config.instructions_for(who),
        false,
        seat.files,
    ))
}

/// What the seat at this place in the conversation on screen is told, with `draft` as its
/// settings, as asked when you name nobody.
#[tauri::command]
fn told_here(window: WebviewWindow, call: State<Call>, seat: usize, draft: Seat) -> Result<String, String> {
    call.lock(&window).told(seat, &draft).ok_or_else(|| "no such seat".into())
}

/// Open a link from a message in the browser. Web addresses only: the text is a model's.
#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("not a web address".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

fn main() -> anyhow::Result<()> {
    // Started by a seat's CLI to serve the project tools: no window then.
    if roundtable::project::serve_if_asked() {
        return Ok(());
    }
    let config = Config::load()?;
    let size = config.zoom;
    let appearance = config.appearance.clone();
    let (wake, woken) = mpsc::channel();
    let notify = wake.clone();
    let engine = Arc::new(Mutex::new(Engine::new(
        config,
        Arc::new(move || {
            let _ = notify.send(());
        }),
    )));
    let fresh = Arc::new(AtomicBool::new(false));
    // The first window shows the conversation the engine starts with.
    let windows: Windows = Arc::new(Mutex::new(HashMap::from([("main".to_string(), locked(&engine).here.key)])));
    let (pumped, again, shown) = (engine.clone(), fresh.clone(), windows.clone());
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Call { engine, windows, wake, fresh, picked: Mutex::default(), scenario: Mutex::default() })
        .manage(Unsaved::default())
        .manage(Terminals::default())
        .manage(Owners::default())
        .on_window_event(|window, event| match event {
            // Files with unsaved changes: the page asks what to do with them, then closes.
            tauri::WindowEvent::CloseRequested { api, .. }
                if locked(&window.state::<Unsaved>().0).get(window.label()).is_some_and(|n| *n > 0) =>
            {
                api.prevent_close();
                let _ = window.emit_to(window.label(), "closing", ());
            }
            // Its conversation carries on until idle; what runs in its terminals ends.
            tauri::WindowEvent::Destroyed => {
                let label = window.label();
                locked(&window.state::<Call>().windows).remove(label);
                locked(&window.state::<Unsaved>().0).remove(label);
                let terminals = window.state::<Terminals>();
                locked(&window.state::<Owners>().0).retain(|(id, owner)| {
                    if owner == label {
                        terminals.close(*id);
                    }
                    owner != label
                });
                let _ = window.state::<Call>().wake.send(());
            }
            _ => {}
        })
        .setup(move |app| {
            make_window(app.handle(), "main", &appearance)?;
            let app = app.handle().clone();
            zoom(&app, size);
            std::thread::spawn(move || pump(app, pumped, shown, woken, again));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            state,
            start_call,
            end_call,
            set_mic,
            set_sound,
            cut,
            say,
            tell,
            attach_pick,
            attach_bytes,
            unattach,
            open_file,
            picture,
            send_now,
            retry,
            unqueue,
            open_link,
            settings,
            default_settings,
            save_servers,
            list_models,
            server_models,
            save_connectors,
            set_connectors,
            add_project,
            remove_project,
            run_task,
            drop_task,
            hand_task,
            set_coder,
            project_sessions,
            tie_session,
            ws_list,
            ws_read,
            ws_stamp,
            ws_write,
            ws_create,
            ws_rename,
            ws_delete,
            ws_unsaved,
            plugin,
            quit,
            term_open,
            term_write,
            term_resize,
            term_close,
            connector_tools,
            apply_settings,
            set_volume,
            preview,
            hush,
            told,
            told_here,
            new_conversation,
            new_like,
            open_conversation,
            open_window,
            delete_conversation,
            archive_conversation,
            rename_conversation,
            export_conversation,
            export_text,
            export_all,
            import_pick,
            import_take,
            scenarios,
            scenario_get,
            scenario_save,
            scenario_new,
            scenario_copy,
            scenario_delete,
            scenario_import,
            scenario_open,
            scenario_take,
            add_seat,
            edit_seats,
            order_seats,
            join_conversation,
            leave_conversation,
            set_brief,
            set_character,
            set_flow,
            snippets
        ])
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // What runs in a terminal ends with the app.
                app.state::<Terminals>().close_all();
                // Ollama would hold the models for minutes after the window is gone.
                roundtable::api::unload();
            }
        });
    Ok(())
}
