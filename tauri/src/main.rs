//! Voice Roundtable in a webview (Tauri).
//!
//! The page in `ui/` draws; this file owns the `Engine`, ticks it and tells the page what
//! changed. The page edits a copy of the settings and sends it back to be applied.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use roundtable::attach;
use roundtable::backup::{self, Held, Parts};
use roundtable::config::{self, Config, Seat};
use roundtable::engine::{Activity, Engine, Mic};
use roundtable::history::Format;
use roundtable::scenario::{self, Scenario};
use roundtable::terminal::{Terminals, Told};
use roundtable::turns::{self, HUMAN, Phase, Speaker, Who};
use roundtable::workspace::{self, Actor};
use roundtable::{appearance, backend, history, plugin};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

/// How often the activity bars are told the level, at most.
const FRAME: Duration = Duration::from_millis(33);

/// The engine, and the way to make the pump look at it again.
struct Call {
    engine: Arc<Mutex<Engine>>,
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
    /// Do something to the engine and have the page hear about it.
    fn with<T>(&self, change: impl FnOnce(&mut Engine) -> T) -> T {
        let out = change(&mut locked(&self.engine));
        let _ = self.wake.send(());
        out
    }
}

fn locked(engine: &Mutex<Engine>) -> MutexGuard<'_, Engine> {
    engine.lock().unwrap_or_else(PoisonError::into_inner)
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
    /// Its projects' names.
    projects: Vec<String>,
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
    to: Option<(String, [u8; 3])>,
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

fn view(engine: &Engine) -> View {
    let config = &engine.config;
    let agent = |who| engine.seat_of(who).map(|seat| seat.icon().to_owned());
    let colour_of = |who| engine.colour_of(who);
    let lines = engine.turns.lines.iter().enumerate().map(|(index, line)| {
        let (kind, name, colour) = match line.speaker {
            Speaker::Human => ("me", engine.turns.me().to_string(), Some(config.colour)),
            Speaker::Model(who) => ("model", who.name().to_string(), Some(colour_of(who))),
            Speaker::Note | Speaker::Failed(_) => ("note", String::new(), None),
            Speaker::Joined(who) => ("joined", who.name().to_string(), Some(colour_of(who))),
            Speaker::Left(who) => ("left", who.name().to_string(), Some(colour_of(who))),
            Speaker::Brief => ("brief", String::new(), None),
            Speaker::Tool { by, .. } => ("tool", by.name().to_string(), Some(colour_of(by))),
            Speaker::Task { by, .. } if by == HUMAN => ("task", "You".to_string(), Some(config.colour)),
            Speaker::Task { by, .. } => ("task", by.name().to_string(), Some(colour_of(by))),
            Speaker::Worked(_) => {
                let project = engine.projects.iter().find(|p| Some(&p.name) == line.project.as_ref());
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
        let to = line.to.map(|to| (to.tag(), colour_of(to)));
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
        let who = who.filter(|who| engine.turns.seats().contains(who)).map(|who| (who.name(), who.tag()));
        let job = match line.speaker {
            Speaker::Task { job, .. } => Some(job),
            _ => None,
        };
        let (project, files) = (line.project.clone(), line.files.clone());
        let retry = engine.turns.retryable(index);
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
            projects: s.projects.clone(),
        }
    };
    let seated = engine.turns.seats();
    let absent: Vec<Who> = engine.cast.iter().map(Seat::who).filter(|who| !seated.contains(who)).collect();
    let mut tags: Vec<_> = engine.cast.iter().map(|seat| (seat.who().tag(), seat.colour)).collect();
    tags.push((turns::tag(engine.turns.me()), config.colour));
    View {
        status: engine.status(),
        live: engine.live(),
        mic_on: engine.mic_on,
        sound_on: engine.sound(),
        mic_broken: engine.mic == Mic::Broken,
        mic_loading: engine.mic == Mic::Loading,
        busy: engine.turns.phase() != Phase::Idle,
        holder: match engine.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some(who.name()),
            Phase::Idle => None,
        },
        floor: match engine.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some((agent(who), colour_of(who))),
            Phase::Idle => None,
        },
        whole: config.colour_messages,
        reply_quote: config.reply_quote,
        fold_notes: config.fold_notes,
        previewing: engine.previewing.as_ref().map(|(_, key)| key.clone()),
        tags,
        me: (engine.turns.me().to_owned(), config.colour),
        picture: config.picture.clone(),
        lines: lines.collect(),
        queued: engine.turns.held().into_iter().map(String::from).collect(),
        attached: engine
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
        current: engine.current,
        brief: engine.turns.brief().to_string(),
        character: engine.character,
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
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_zoom(percent as f64 / 100.0);
    }
}

/// Ticks the engine whenever something happened, and while the bars move, and sends the page
/// what changed: `state` for the view, `level` for the activity bars (the loudness at the mic
/// or the speaker).
fn pump(app: AppHandle, engine: Arc<Mutex<Engine>>, woken: Receiver<()>, fresh: Arc<AtomicBool>) {
    let (mut shown, mut bars) = (None::<View>, None::<Activity>);
    let (mut meter, mut metered) = (0.0, Instant::now());
    // The folders watched for changes, and the watch on them: those of the projects on screen.
    let mut watched: (Vec<PathBuf>, Option<workspace::Watch>) = Default::default();
    let mut wait = FRAME;
    loop {
        if woken.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        while woken.try_recv().is_ok() {}
        if fresh.swap(false, Ordering::Relaxed) {
            (shown, bars) = (None, None);
        }
        let (view, activity, quiet, moving, projects) = {
            let mut engine = locked(&engine);
            let quiet = engine.tick();
            // The meter falls a step a frame: a burst of events must not make it fall faster.
            if metered.elapsed() >= FRAME {
                meter = engine.meter(meter);
                metered = Instant::now();
            }
            let activity = engine.activity(meter);
            let folders: Vec<PathBuf> = engine.projects.iter().map(|p| p.path.clone()).collect();
            let projects = (folders != watched.0).then(|| engine.projects.clone());
            (view(&engine), activity, quiet, engine.mic_open() || activity.moving, projects)
        };
        if let Some(projects) = projects {
            let page = app.clone();
            // The page hears which folders changed, each by its project's place and a path in it.
            let watch = workspace::watch(&projects, move |changes| drop(page.emit("files", changes)));
            watched = (projects.into_iter().map(|p| p.path).collect(), watch.ok());
        }
        if shown.as_ref() != Some(&view) {
            let _ = app.emit("state", &view);
            shown = Some(view);
        }
        if bars != Some(activity) {
            let _ = app.emit("level", activity);
            bars = Some(activity);
        }
        wait = if moving { FRAME } else { quiet.unwrap_or(Duration::from_secs(1)) };
    }
}

#[tauri::command]
fn state(call: State<Call>) -> View {
    call.fresh.store(true, Ordering::Relaxed);
    call.with(|engine| view(engine))
}

#[tauri::command]
fn start_call(call: State<Call>) {
    call.with(Engine::start_call)
}

#[tauri::command]
fn end_call(call: State<Call>) {
    call.with(Engine::end_call)
}

#[tauri::command]
fn set_mic(call: State<Call>, on: bool) {
    call.with(|engine| engine.set_mic(on))
}

#[tauri::command]
fn set_sound(call: State<Call>, on: bool) {
    call.with(|engine| engine.set_sound(on))
}

#[tauri::command]
fn cut(call: State<Call>) {
    call.with(Engine::cut)
}

#[tauri::command]
fn say(call: State<Call>, text: String) {
    call.with(|engine| engine.say(&text))
}

/// Pick files to attach to the message being typed. What cannot be attached is said in a note.
#[tauri::command(async)]
fn attach_pick(app: AppHandle) {
    let picked = dialog(&app)
        .set_title("Attach")
        .add_filter("Images, text and PDFs", &["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "md", "csv", "json"])
        .add_filter("All files", &["*"])
        .pick_files()
        .unwrap_or_default();
    let call = app.state::<Call>();
    for path in picked {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let taken = std::fs::read(&path).map_err(anyhow::Error::from).and_then(|bytes| attach::upload(&name, bytes));
        call.with(|engine| {
            if let Err(why) = taken.map_err(|e| format!("{e:#}")).and_then(|upload| engine.attach(upload)) {
                engine.turns.note(&format!("Not attached: {why}"));
            }
        });
    }
}

/// Attach a pasted or dropped file: its bytes are the body, its name the `name` header.
#[tauri::command]
fn attach_bytes(call: State<Call>, request: tauri::ipc::Request) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("no file".into());
    };
    let name = request.headers().get("name").and_then(|v| v.to_str().ok()).unwrap_or("pasted");
    let name = percent_decoded(name);
    let upload = attach::upload(&name, bytes.clone()).map_err(|e| format!("{e:#}"))?;
    call.with(|engine| engine.attach(upload))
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
fn unattach(call: State<Call>, index: usize) {
    call.with(|engine| {
        if index < engine.attached.len() {
            engine.attached.remove(index);
        }
    })
}

/// Open a file attached in the conversation on screen. Images and PDFs open in their viewer;
/// anything else is shown in Explorer, so a file named `.bat` is never run.
#[tauri::command]
fn open_file(app: AppHandle, name: String) -> Result<(), String> {
    let path = locked(&app.state::<Call>().engine).file_path(&name).ok_or("that file is gone")?;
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
fn picture(call: State<Call>, name: String) -> Result<tauri::ipc::Response, String> {
    let path = locked(&call.engine).file_path(&name).ok_or("that file is gone")?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    match attach::kind_of(&bytes) {
        Some(attach::Kind::Image(_)) => Ok(tauri::ipc::Response::new(bytes)),
        Some(attach::Kind::Text) if attach::is_svg(&bytes) => Ok(tauri::ipc::Response::new(bytes)),
        _ => Err("not a picture".into()),
    }
}

/// Write to one seat alone. With `answer` it is asked to answer, privately.
#[tauri::command]
fn tell(call: State<Call>, name: String, text: String, answer: bool) {
    call.with(|engine| engine.tell(&name, &text, answer))
}

/// Send a waiting message now, cutting off whoever has the floor.
#[tauri::command]
fn send_now(call: State<Call>, index: usize) {
    call.with(|engine| engine.send_now(index))
}

/// Try a failed turn again, by its line.
#[tauri::command]
fn retry(call: State<Call>, index: usize) {
    call.with(|engine| engine.retry(index))
}

/// Throw a waiting message away.
#[tauri::command]
fn unqueue(call: State<Call>, index: usize) {
    call.with(|engine| engine.turns.unhold(index))
}

/// Start afresh. A call that is running carries on in the new conversation.
#[tauri::command]
fn new_conversation(call: State<Call>) {
    call.with(Engine::new_listed)
}

/// Start afresh with the seats and instructions of conversation `id`.
#[tauri::command]
fn new_like(call: State<Call>, id: u64) {
    call.with(|engine| engine.new_like(id))
}

/// Show a saved conversation. Any call ends: resuming it takes Start call.
#[tauri::command]
fn open_conversation(call: State<Call>, id: u64) {
    call.with(|engine| engine.open(id))
}

#[tauri::command]
fn delete_conversation(call: State<Call>, id: u64) {
    call.with(|engine| engine.delete(id))
}

/// Move a conversation out of the main list, or back into it.
#[tauri::command]
fn archive_conversation(call: State<Call>, id: u64, archived: bool) {
    call.with(|engine| engine.archive(id, archived))
}

/// Give a conversation a title. An empty one gives it back the title it had by itself.
#[tauri::command]
fn rename_conversation(call: State<Call>, id: u64, title: String) {
    call.with(|engine| engine.rename(id, &title))
}

/// A file dialog over the app's window.
fn dialog(app: &AppHandle) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    match app.get_webview_window("main") {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    }
}

/// Show what was exported in Explorer, or say in the window why it was not.
fn exported(app: &AppHandle, done: anyhow::Result<PathBuf>) {
    match done {
        Ok(path) => drop(app.opener().reveal_item_in_dir(path)),
        Err(e) => app.state::<Call>().with(|engine| engine.turns.note(&format!("Not exported: {e:#}"))),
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
fn export_conversation(app: AppHandle, id: u64, format: Format) {
    let call = app.state::<Call>();
    let (folder, name, me, ask) = {
        let engine = locked(&call.engine);
        let listed = engine.history.iter().find(|s| s.id == id);
        let name = listed.map(|s| history::export_name(s, format));
        (engine.folder(), name, engine.turns.me().to_owned(), engine.config.ask_where)
    };
    let Some(name) = name else { return };
    if !ask {
        let to = downloads(&app).map(|dir| untaken(&dir, &name));
        return exported(&app, to.and_then(|to| history::export(&folder, id, &to, format, &me).map(|()| to)));
    }
    let picked = dialog(&app).set_file_name(name).add_filter(format.label(), &[format.ext()]).save_file();
    if let Some(to) = picked {
        exported(&app, history::export(&folder, id, &to, format, &me).map(|()| to));
    }
}

/// A conversation as it is exported, for the page to put on the clipboard.
#[tauri::command]
fn export_text(call: State<Call>, id: u64, format: Format) -> Result<String, String> {
    let engine = locked(&call.engine);
    history::export_text(&engine.folder(), id, format, engine.turns.me()).map_err(|e| format!("{e:#}"))
}

/// Save every conversation into a folder or a zip file you pick, or into a new one in
/// Downloads, one file each. With more than conversations picked, everything goes into one
/// backup zip. `ask` and `zip` come from the settings window, which may not have saved them yet.
#[tauri::command(async)]
fn export_all(app: AppHandle, format: Format, ask: bool, zip: bool, parts: Parts) {
    let call = app.state::<Call>();
    let (folder, me, config) = {
        let engine = locked(&call.engine);
        (engine.folder(), engine.turns.me().to_owned(), engine.config.clone())
    };
    let backup = !parts.conversations_only();
    let zip = zip || backup;
    let name = match backup {
        true => format!("Roundtable backup {}", history::today()),
        false => format!("Roundtable conversations {}", history::today()),
    };
    let to = match (ask, zip) {
        (true, true) => dialog(&app).set_file_name(format!("{name}.zip")).add_filter("Zip", &["zip"]).save_file(),
        (true, false) => dialog(&app).set_title("Export all conversations to").pick_folder(),
        (false, _) => {
            let made = downloads(&app).and_then(|dir| match zip {
                true => Ok(untaken(&dir, &format!("{name}.zip"))),
                false => {
                    let into = untaken(&dir, &name);
                    std::fs::create_dir(&into).map(|()| into).map_err(Into::into)
                }
            });
            match made {
                Ok(to) => Some(to),
                Err(e) => return exported(&app, Err(e)),
            }
        }
    };
    let Some(to) = to else { return };
    let done = match (backup, zip) {
        (true, _) => backup::write(&config, &folder, &to, parts, format, &me),
        (false, true) => history::export_zip(&folder, &to, format, &me),
        (false, false) => history::export_all(&folder, &to, format, &me),
    };
    exported(&app, done.map(|_| to));
}

/// Pick a folder for the seats of the conversation on screen to read. The page never names one.
#[tauri::command(async)]
fn add_project(app: AppHandle) {
    let Some(folder) = dialog(&app).set_title("A project the seats may read").pick_folder() else { return };
    app.state::<Call>().with(|engine| engine.add_project(&folder));
}

/// Let the task at this line of the conversation on screen run.
#[tauri::command]
fn run_task(call: State<Call>, index: usize) {
    call.with(|engine| engine.run_task(index))
}

/// Do not run the task at this line, or stop it.
#[tauri::command]
fn drop_task(call: State<Call>, index: usize) {
    call.with(|engine| engine.drop_task(index))
}

/// Hand work to a project's code agent yourself.
#[tauri::command]
fn hand_task(call: State<Call>, project: String, text: String) {
    call.with(|engine| engine.hand(&project, &text))
}

/// Who does the work handed to a project.
#[tauri::command]
fn set_coder(call: State<Call>, project: String, coder: roundtable::project::Coder) {
    call.with(|engine| engine.set_coder(&project, coder))
}

/// The Claude Code sessions of a project's folder, newest first: its id, what was first asked
/// in it, and when it last changed.
#[tauri::command]
fn project_sessions(call: State<Call>, project: String) -> Vec<roundtable::project::Session> {
    locked(&call.engine).sessions_of(&project)
}

/// The session work handed to a project goes on in, none for a new one; `fork` branches off it.
#[tauri::command]
fn tie_session(call: State<Call>, project: String, session: Option<String>, fork: bool) {
    call.with(|engine| engine.tie(&project, session, fork))
}

/// Stop the seats of the conversation on screen reading a project.
#[tauri::command]
fn remove_project(call: State<Call>, name: String) {
    call.with(|engine| engine.remove_project(&name))
}

/// The projects of the conversation on screen, to work on without holding the engine.
fn projects_of(call: &Call) -> Vec<roundtable::project::Project> {
    locked(&call.engine).projects.clone()
}

/// An error as the page shows it.
fn said<T>(done: anyhow::Result<T>) -> Result<T, String> {
    done.map_err(|e| format!("{e:#}"))
}

/// What is in a folder of a project: the project by its place in the list, the folder by its
/// path inside it. The page never names a path of the disk, here or in the commands below.
#[tauri::command(async)]
fn ws_list(call: State<'_, Call>, project: usize, path: String) -> Result<Vec<workspace::Entry>, String> {
    said(workspace::list(&projects_of(&call), Actor::User, project, &path))
}

/// A file's text, for the editor.
#[tauri::command(async)]
fn ws_read(call: State<'_, Call>, project: usize, path: String) -> Result<workspace::Opened, String> {
    said(workspace::read(&projects_of(&call), Actor::User, project, &path))
}

/// What a file is like on disk now, to tell whether one that is open changed.
#[tauri::command(async)]
fn ws_stamp(call: State<'_, Call>, project: usize, path: String) -> Result<String, String> {
    said(workspace::stamp_of(&projects_of(&call), Actor::User, project, &path))
}

/// Save a file: only if it is as it was when read (`since`), unless `force`.
#[tauri::command(async)]
fn ws_write(
    call: State<'_, Call>,
    project: usize,
    path: String,
    text: String,
    since: Option<String>,
    force: bool,
) -> Result<workspace::Saved, String> {
    said(workspace::write(&projects_of(&call), Actor::User, project, &path, &text, since.as_deref(), force))
}

/// Make an empty file, or a folder.
#[tauri::command(async)]
fn ws_create(call: State<'_, Call>, project: usize, path: String, dir: bool) -> Result<(), String> {
    said(workspace::create(&projects_of(&call), Actor::User, project, &path, dir))
}

#[tauri::command(async)]
fn ws_rename(call: State<'_, Call>, project: usize, path: String, to: String) -> Result<(), String> {
    said(workspace::rename(&projects_of(&call), Actor::User, project, &path, &to))
}

/// Move a file or folder to the recycle bin.
#[tauri::command(async)]
fn ws_delete(call: State<'_, Call>, project: usize, path: String) -> Result<(), String> {
    said(workspace::delete(&projects_of(&call), Actor::User, project, &path))
}

/// Open a terminal in a folder of a project, the size the page has room for, and say its
/// number. What it prints reaches the page as `term` events, base64, and its end as `term-exit`.
/// It starts nowhere but inside a project: the folder goes through the workspace's check.
#[tauri::command(async)]
fn term_open(
    app: AppHandle,
    call: State<'_, Call>,
    terminals: State<'_, Terminals>,
    project: usize,
    path: String,
    cols: u16,
    rows: u16,
) -> Result<u32, String> {
    let (projects, settings) = {
        let engine = locked(&call.engine);
        (engine.projects.clone(), engine.config.terminal.clone())
    };
    let folder = said(workspace::folder(&projects, Actor::User, project, &path))?;
    said(terminals.open(&settings, &folder, cols, rows, move |id, told| {
        let _ = match told {
            Told::Printed(bytes) => app.emit("term", (id, backend::base64(&bytes))),
            Told::Ended => app.emit("term-exit", id),
        };
    }))
}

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
    call: State<'_, Call>,
    id: String,
    name: String,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let (projects, on, config) = {
        let engine = locked(&call.engine);
        (engine.projects.clone(), plugin::on(&engine.config), engine.config.clone())
    };
    let plugin = plugin::by_id(&id).filter(|_| on.contains(&id)).ok_or_else(|| format!("the {id} plugin is off"))?;
    said(plugin.command(&config, &projects, &name, args))
}

/// How many files open in the editor hold changes that are not saved. While there are any,
/// closing the window asks the page first.
#[derive(Default)]
struct Unsaved(AtomicUsize);

#[tauri::command]
fn ws_unsaved(unsaved: State<Unsaved>, count: usize) {
    unsaved.0.store(count, Ordering::Relaxed);
}

/// Close the app: the page calls this once it has asked about unsaved files.
#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Pick files to import from, and say what they hold. None when nothing was picked.
#[tauri::command(async)]
fn import_pick(app: AppHandle) -> Option<Held> {
    let picked = dialog(&app).set_title("Import").add_filter("Exports", &["json", "zip"]).pick_files()?;
    let held = backup::peek(&picked);
    *app.state::<Call>().picked.lock().unwrap_or_else(PoisonError::into_inner) = picked;
    Some(held)
}

/// Take the parts ticked from the files picked last, and say in a line what was added.
#[tauri::command(async)]
fn import_take(app: AppHandle, parts: Parts) -> Result<String, String> {
    let call = app.state::<Call>();
    let paths = std::mem::take(&mut *call.picked.lock().unwrap_or_else(PoisonError::into_inner));
    if paths.is_empty() {
        return Err("no files picked".into());
    }
    let (config, folder) = {
        let engine = locked(&call.engine);
        (engine.config.clone(), engine.folder())
    };
    // What was taken before a part failed is there all the same: look at it again either way.
    let mut taken = backup::take(&config, &folder, &paths, parts).map_err(|e| {
        call.with(|engine| engine.restored(None));
        format!("{e:#}")
    })?;
    let changed = taken.config.take();
    call.with(|engine| engine.restored(changed));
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
fn scenario_import(app: AppHandle) -> Result<Option<String>, String> {
    let Some(folder) = dialog(&app).set_title("A scenario's folder").pick_folder() else { return Ok(None) };
    scenario::import(&library(&app.state::<Call>()), &folder).map(Some).map_err(shown)
}

/// Read one of the app's scenarios to start, and say what it holds.
#[tauri::command(async)]
fn scenario_open(app: AppHandle, id: String) -> Result<Peek, String> {
    let call = app.state::<Call>();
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
fn scenario_take(call: State<Call>, agents: Vec<String>, modifiers: Vec<usize>) -> Result<String, String> {
    let taken = call.scenario.lock().unwrap_or_else(PoisonError::into_inner).take();
    let read = taken.ok_or("no scenario picked")?;
    call.with(|engine| engine.scenario(&read, &agents, &modifiers));
    Ok(read.opening)
}

/// Give the conversation on screen a seat of its own, copied from one in the settings.
#[tauri::command]
fn add_seat(call: State<Call>, name: String) {
    call.with(|engine| engine.add(&name))
}

/// Change the seats of the conversation on screen. Returns their names as they now are.
#[tauri::command]
fn edit_seats(call: State<Call>, seats: Vec<Seat>) -> Vec<String> {
    call.with(|engine| engine.edit(seats))
}

/// Seat those in the conversation on screen in this order.
#[tauri::command]
fn order_seats(call: State<Call>, names: Vec<String>) {
    call.with(|engine| engine.order(&names))
}

/// Bring back somebody who left the conversation on screen.
#[tauri::command]
fn join_conversation(call: State<Call>, name: String) {
    call.with(|engine| engine.join(&name))
}

/// Take a seat out of the conversation on screen.
#[tauri::command]
fn leave_conversation(call: State<Call>, name: String) {
    call.with(|engine| engine.leave(&name))
}

/// Set the instructions for the conversation on screen.
#[tauri::command]
fn set_brief(call: State<Call>, text: String) {
    call.with(|engine| engine.brief(&text))
}

/// Turn character mode on or off for the conversation on screen.
#[tauri::command]
fn set_character(call: State<Call>, on: bool) {
    call.with(|engine| engine.set_character(on))
}

/// The snippets, for the message box's menu.
#[tauri::command]
fn snippets(call: State<Call>) -> Vec<config::Snippet> {
    locked(&call.engine).config.snippets.clone()
}

#[tauri::command]
fn settings(call: State<Call>) -> Settings {
    let engine = locked(&call.engine);
    let config = engine.config.clone();
    let named = engine.cast.iter().filter(|seat| engine.turns.names(seat.who()));
    Settings {
        cast: engine.cast.clone(),
        fixed: named.map(|seat| seat.name.clone()).collect(),
        voices: config.voices(),
        names: [&config::FEMALE_NAMES, &config::MALE_NAMES],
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
fn save_servers(call: State<Call>, servers: Vec<config::Server>) -> Result<(), String> {
    call.with(|engine| engine.save_servers(&servers))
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
fn save_connectors(call: State<Call>, connectors: Vec<config::Link>) -> Result<(), String> {
    call.with(|engine| engine.save_connectors(&connectors))
}

/// Turn these connectors on in the conversation on screen, and the others off.
#[tauri::command]
fn set_connectors(call: State<Call>, on: Vec<String>) {
    call.with(|engine| engine.set_connectors(&on))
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
fn apply_settings(app: AppHandle, call: State<Call>, mut config: Config) -> Result<Applied, String> {
    config.zoom = config.zoom.clamp(*config::ZOOM.start(), *config::ZOOM.end());
    config.volume = config.volume.min(100);
    zoom(&app, config.zoom);
    Ok(call.with(|engine| {
        // The page never sees the folder the settings live in.
        config.base = engine.config.base.clone();
        let saved = engine.apply(config);
        Applied { saved, names: engine.config.seats.iter().map(|seat| seat.name.clone()).collect() }
    }))
}

/// Volume is heard while the slider moves, before the change is saved.
#[tauri::command]
fn set_volume(call: State<Call>, percent: u32) {
    locked(&call.engine).set_volume(percent.min(100))
}

/// Play a sample of a voice as set up in the settings window.
#[tauri::command]
fn preview(call: State<Call>, key: String, voice: Seat) {
    call.with(|engine| engine.preview(key, voice))
}

#[tauri::command]
fn hush(call: State<Call>) {
    call.with(Engine::hush)
}

/// What the agent at this place in the settings would be told with these settings, as asked
/// when you name nobody, in a call with every agent offered under Add a seat. No
/// conversation's instructions: it is in none.
#[tauri::command]
fn told(call: State<Call>, seat: usize, mut config: Config) -> Result<String, String> {
    config.tidy();
    let seat = config.seats.get(seat).ok_or("no such seat")?;
    let who = seat.who();
    let others: Vec<Who> = config.enabled().into_iter().filter(|w| *w != who).collect();
    let engine = locked(&call.engine);
    Ok(backend::system_prompt(
        who,
        &config.me(),
        &others,
        false,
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
fn told_here(call: State<Call>, seat: usize, draft: Seat) -> Result<String, String> {
    locked(&call.engine).told(seat, &draft).ok_or_else(|| "no such seat".into())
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
    // The page is drawn in the theme from the start, not dark first: it reads this as it loads.
    let look = format!("window.appearanceAtStart = {};", serde_json::to_string(&config.appearance)?);
    let (wake, woken) = mpsc::channel();
    let notify = wake.clone();
    let engine = Arc::new(Mutex::new(Engine::new(
        config,
        Arc::new(move || {
            let _ = notify.send(());
        }),
    )));
    let fresh = Arc::new(AtomicBool::new(false));
    let (pumped, again) = (engine.clone(), fresh.clone());
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Call { engine, wake, fresh, picked: Mutex::default(), scenario: Mutex::default() })
        .manage(Unsaved::default())
        .manage(Terminals::default())
        .on_window_event(|window, event| {
            // Files with unsaved changes: the page asks what to do with them, then quits.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Unsaved>().0.load(Ordering::Relaxed) > 0
            {
                api.prevent_close();
                let _ = window.emit("closing", ());
            }
        })
        .setup(move |app| {
            let made = app.config().app.windows.first().ok_or("no window in tauri.conf.json")?.clone();
            tauri::WebviewWindowBuilder::from_config(app, &made)?.initialization_script(&look).build()?;
            let app = app.handle().clone();
            zoom(&app, size);
            std::thread::spawn(move || pump(app, pumped, woken, again));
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
