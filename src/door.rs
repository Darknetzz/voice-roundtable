//! What a phone may do, and what it is sent, whichever program it talks to: the window's, a server
//! without one, or the app on the phone itself (`own.rs`).
//!
//! A phone is like a window: it shows one conversation, under the label `phone-<id>` in
//! `Windows`, or none while it shows the list. Unlike a window it may show one that is on
//! screen here too. What it may ask for is the list in `asked`, and nothing else: no files,
//! terminals or keys, and of the settings what `settings` lists.

pub mod own;
mod settings;

use crate::config::{Agent, Provider, Seat};
use crate::engine::{Activity, Engine, Key, Mic};
use crate::line::{Answer, Host, Link, Phone, Sound, changes};
use crate::news::News;
use crate::place::{Far, Site};
use crate::view::{self, View};
use crate::{api, attach, backup, history};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fmt::Display;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// How often the activity bars are told the level, at most.
pub const FRAME: Duration = Duration::from_millis(33);
/// How long a server has to answer when it is asked for its models.
const ANSWER: Duration = Duration::from_secs(10);

/// Which conversation each window shows, by the window's label, and each phone that shows one.
pub type Windows = Arc<Mutex<HashMap<String, Key>>>;

pub fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An error as it is shown.
pub fn said<T, E: Display>(done: Result<T, E>) -> Result<T, String> {
    done.map_err(|e| format!("{e:#}"))
}

/// The bytes of a file kept in a conversation, if it is a picture.
pub fn picture(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = said(std::fs::read(path))?;
    match attach::kind_of(&bytes) {
        Some(attach::Kind::Image(_)) => Ok(bytes),
        Some(attach::Kind::Text) if attach::is_svg(&bytes) => Ok(bytes),
        _ => Err("not a picture".into()),
    }
}

/// The models a server offers.
pub fn models_of(provider: Provider) -> Result<Vec<String>, String> {
    let provider = said(provider.expanded())?;
    said(api::models(&provider, ANSWER))
}

/// How a phone's label starts: no window's does.
const LABEL: &str = "phone-";

pub fn label(phone: u64) -> String {
    format!("{LABEL}{phone}")
}

pub fn is_phone(label: &str) -> bool {
    label.starts_with(LABEL)
}

/// How long the user has to let a phone have the servers' keys.
const KEYS_WITHIN: Duration = Duration::from_secs(180);

/// A phone that asks for the servers' keys, and waits for the user to say so on the computer.
struct KeysAsked {
    /// Tells it from others: a late answer to one is none to the next.
    number: u64,
    phone: u64,
    name: String,
    answer: Sender<bool>,
}

/// The phones connected now, and where the call is: on one of them, maybe.
pub struct Phones {
    links: Mutex<HashMap<u64, Link>>,
    site: Site,
    keys: Mutex<Option<KeysAsked>>,
    asked: AtomicU64,
}

impl Phones {
    pub fn new(site: Site) -> Phones {
        Phones { links: Mutex::default(), site, keys: Mutex::default(), asked: AtomicU64::new(0) }
    }

    /// The phone that asks for the servers' keys, if one does: the question's number, and its name.
    pub fn keys_asked(&self) -> Option<(u64, String)> {
        locked(&self.keys).as_ref().map(|asked| (asked.number, asked.name.clone()))
    }

    /// Answer that question. The phone has the keys this once.
    pub fn allow_keys(&self, number: u64, yes: bool) {
        if let Some(asked) = locked(&self.keys).take_if(|asked| asked.number == number) {
            let _ = asked.answer.send(yes);
        }
    }

    pub fn connected(&self) -> Vec<(u64, Link)> {
        locked(&self.links).iter().map(|(id, link)| (*id, link.clone())).collect()
    }
}

/// The fields of `View` a phone draws. The others are about this computer: its windows, folders,
/// connectors and how things look here.
const DRAWN: &[&str] = &[
    "status",
    "live",
    "call_place",
    "mic_on",
    "sound_on",
    "mic_broken",
    "mic_loading",
    "busy",
    "holder",
    "tags",
    "groups",
    "me",
    "picture",
    "lines",
    "edition",
    "queued",
    "attached",
    "history",
    "cast",
    "absent",
    "templates",
    "full",
    "current",
    "key",
    "brief",
    "character",
    "spaced",
    "actions",
    "past",
    "memories",
    "flow",
    "whispers",
    "open_notes",
    "fair",
    "tag_space",
    "connectors",
];

/// What phone `id` has while it shows the conversation being worked on: `call_here` when that is in
/// a call on this phone, and `mic_open` while it is to send what its microphone hears.
fn shown(engine: &Engine, view: &View, id: u64) -> Value {
    let mut all = serde_json::to_value(view).unwrap_or_default();
    if let Some(fields) = all.as_object_mut() {
        fields.retain(|key, _| DRAWN.contains(&key.as_str()));
        // There is no such key.
        fields.insert("status".into(), view.status.replace(" · Esc cuts them off", "").into());
        // What a seat proposes to remember is settled on the computer.
        for line in fields.get_mut("lines").and_then(Value::as_array_mut).into_iter().flatten() {
            if line["kind"] == "remember" {
                let said = match line["proposed"][1].as_str() {
                    Some("asked") => "Keep or dismiss it on the computer.",
                    Some("kept") => "Kept.",
                    _ => "Dismissed.",
                };
                let word = |key: &str| line[key].as_str().unwrap_or_default().to_string();
                let text = format!("{} proposes to remember: {} {said}", word("name"), word("text"));
                (line["kind"], line["text"]) = ("note".into(), text.into());
            }
            if line["kind"] == "roll" {
                let text = format!("{} {}", line["name"].as_str().unwrap_or(""), line["text"].as_str().unwrap_or(""));
                (line["kind"], line["text"]) = ("note".into(), text.into());
            }
            if line["kind"] == "vote" || line["kind"] == "tally" {
                let text = line["text"].as_str().unwrap_or("").replacen('\n', ": ", 1);
                let text = match line["name"].as_str().filter(|name| !name.is_empty()) {
                    Some(name) => format!("{name} voted {text}"),
                    None => format!("The votes: {text}"),
                };
                (line["kind"], line["text"]) = ("note".into(), text.into());
            }
            // Nor is a command let run from a phone.
            if line["kind"] == "command" || line["kind"] == "output" {
                let word = |key: &str| line[key].as_str().unwrap_or_default().to_string();
                let far = match line["job"].as_str() {
                    None => "",
                    Some("asked") if line["queued"] == true => " It is next in line.",
                    Some("asked") => " Let it run on the computer.",
                    Some("running") => " It is running.",
                    Some("dropped") => " It was not run.",
                    Some(_) => " It ran.",
                };
                let text = match line["kind"] == "command" {
                    true => {
                        format!("{} asks to run in {}: {}\n{}", word("name"), word("project"), word("text"), far.trim())
                    }
                    false => format!(
                        "The command in {} ended. {}",
                        word("project"),
                        word("text").lines().next().unwrap_or("")
                    ),
                };
                (line["kind"], line["text"]) = ("note".into(), text.into());
            }
            // One is cancelled on the computer.
            if line["kind"] == "remind" || line["kind"] == "due" {
                let (name, text) = (line["name"].as_str().unwrap_or(""), line["text"].as_str().unwrap_or(""));
                let when = crate::reminders::told(line["reminder"][0].as_u64().unwrap_or(0));
                let text = match line["reminder"][2].as_str() {
                    None => format!("Reminder: {text}"),
                    Some("dropped") => format!("{name} set a reminder for {when}: {text}. Cancelled."),
                    Some(_) => format!("{name} set a reminder for {when}: {text}"),
                };
                (line["kind"], line["text"]) = ("note".into(), text.into());
            }
            // The board itself is shown on the computer.
            if line["kind"] == "board" {
                let word = |key: &str| line[key].as_str().unwrap_or_default().to_string();
                let text = match line["boarded"].as_str() {
                    Some("refused") => format!("{} could not change the board: {}", word("name"), word("text")),
                    Some("undone") => format!("{} {} on the board. Undone.", word("name"), word("text")),
                    _ => format!("{} {} on the board", word("name"), word("text")),
                };
                (line["kind"], line["text"]) = ("note".into(), text.into());
            }
        }
        let here = engine.calling() && engine.call_on(id);
        fields.insert("call_here".into(), here.into());
        fields.insert("mic_open".into(), (here && engine.mic_open()).into());
    }
    all
}

/// What a phone showing the list has.
fn home(engine: &Engine) -> Value {
    json!({ "history": view::listed(engine, &[]), "me": (engine.config.me(), engine.config.colour) })
}

/// What a phone was last sent, and over which connection: a new one has nothing yet.
#[derive(Default)]
struct Told {
    session: u64,
    state: Value,
    bars: Option<Activity>,
}

impl Told {
    fn tell(&mut self, link: &Link, state: Value, bars: Option<Activity>) {
        if self.session != link.session {
            *self = Told { session: link.session, ..Told::default() };
        }
        if let Some(changed) = changes(&self.state, &state) {
            link.send(&json!({ "state": changed }));
            self.state = state;
        }
        if bars != self.bars {
            link.send(&json!({ "level": bars }));
            self.bars = bars;
        }
    }
}

/// What only the phone's own user may ask for (`Phone::owner`): servers, agents, and deleting.
const OWNERS: &[&str] =
    &["servers", "save_server", "delete_server", "add_agent", "delete_agent", "take_setup", "delete"];

/// An argument of a request.
fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args[name].clone()).map_err(|_| format!("{name} is missing or wrong"))
}

/// Refuse a line named by its place if the conversation changed since the phone was sent it. An older
/// app does not say what it had.
fn unchanged(engine: &Engine, args: &Value) -> anyhow::Result<()> {
    args["edition"].as_u64().map_or(Ok(()), |edition| engine.unchanged(edition))
}

/// What `Door` tells the program it is in.
pub enum Changed {
    /// A phone changed settings: a window that has them open holds a copy, which would undo it.
    Settings,
    /// Which phones there are, or one that waits to be let in.
    Phones,
    /// What is new in the conversations. Only `run` tells of it: the window's own loop has notifications of its own.
    News(Vec<News>),
}

/// The app, as a phone knows it.
pub struct Door {
    pub engine: Arc<Mutex<Engine>>,
    pub windows: Windows,
    pub wake: Sender<()>,
    pub phones: Arc<Phones>,
    /// Called with nothing locked.
    pub told: Box<dyn Fn(Changed) + Send + Sync>,
}

impl Door {
    /// Do something to the conversation the phone shows, as `Call::with` does for a window.
    fn with<T>(&self, phone: &Phone, change: impl FnOnce(&mut Engine) -> T) -> Result<T, String> {
        let mut engine = locked(&self.engine);
        let key = locked(&self.windows).get(&label(phone.id)).copied();
        if !key.is_some_and(|key| engine.focus(key)) {
            return Err("no conversation is open".into());
        }
        let out = change(&mut engine);
        locked(&self.windows).insert(label(phone.id), engine.here.key);
        drop(engine);
        let _ = self.wake.send(());
        Ok(out)
    }

    /// The models a seat can be given and which is its default. The engine is not held while its CLI or
    /// server is asked.
    fn models(&self, seat: &Seat) -> Result<Value, String> {
        if Agent::SEATED.contains(&seat.agent) {
            let cli = locked(&self.engine).cli(seat.agent)?;
            return Ok(json!(said(cli.offered(false))?));
        }
        let provider = locked(&self.engine).server_of(seat).ok_or("it has no server any more")?;
        let default = Some(provider.model.clone()).filter(|model| !model.trim().is_empty());
        let models: Vec<Value> = models_of(provider)?.into_iter().map(|id| json!({ "id": id, "label": id })).collect();
        Ok(json!({ "default": default, "models": models }))
    }

    /// Whether the user lets this phone have the servers' keys. Waits for them to say.
    fn may_have_keys(&self, phone: &Phone) -> Result<(), String> {
        // The engine on a phone never gives its keys to a screen.
        if phone.owner {
            return Err("a phone cannot do that (setup_keys)".into());
        }
        let (answer, answered) = std::sync::mpsc::channel();
        let number = self.phones.asked.fetch_add(1, Ordering::Relaxed) + 1;
        {
            // Under the lock `gone` takes, so one that is gone leaves no question behind.
            let links = locked(&self.phones.links);
            if !links.contains_key(&phone.id) {
                return Err("not connected".into());
            }
            let mut keys = locked(&self.phones.keys);
            if keys.is_some() {
                return Err("the computer is already asked: answer that first".into());
            }
            *keys = Some(KeysAsked { number, phone: phone.id, name: phone.name.clone(), answer });
        }
        (self.told)(Changed::Phones);
        let said = answered.recv_timeout(KEYS_WITHIN);
        // Nobody answered: the question goes.
        self.phones.allow_keys(number, false);
        (self.told)(Changed::Phones);
        match said {
            Ok(true) => Ok(()),
            Ok(false) => Err("it was not allowed on the computer".into()),
            Err(_) => Err("nobody allowed it on the computer in time".into()),
        }
    }

    /// Show the phone a conversation, saved or new, beside whatever the windows show.
    fn open(&self, phone: &Phone, find: impl FnOnce(&mut Engine) -> Result<Key, String>) -> Result<(), String> {
        let mut engine = locked(&self.engine);
        let key = find(&mut engine)?;
        engine.hang_up(phone.id, Some(key));
        // Before the engine is let go, or the next tick would close it as idle.
        locked(&self.windows).insert(label(phone.id), key);
        drop(engine);
        let _ = self.wake.send(());
        Ok(())
    }
}

/// Whether conversation `id` is one that is kept.
fn known(engine: &Engine, id: u64) -> Result<(), String> {
    engine.history.iter().any(|kept| kept.id == id).then_some(()).ok_or_else(|| "that conversation is gone".into())
}

impl Host for Door {
    fn came(&self, phone: &Phone, link: Link) {
        // It starts at the list, whatever an older connection of it showed.
        locked(&self.windows).remove(&label(phone.id));
        // A call on it goes on over the new connection.
        if let Some(far) = self.phones.site.far().filter(|far| far.phone() == phone.id) {
            far.back(link.way());
        }
        locked(&self.phones.links).insert(phone.id, link);
        let _ = self.wake.send(());
    }

    fn gone(&self, phone: u64, session: u64) {
        let mut phones = locked(&self.phones.links);
        if phones.get(&phone).is_none_or(|link| link.session != session) {
            return;
        }
        phones.remove(&phone);
        // Whoever has its token next is not who the user is asked about.
        let unasked = locked(&self.phones.keys).take_if(|asked| asked.phone == phone).is_some();
        // Before another connection of it can be there: its sound would be lost.
        if let Some(far) = self.phones.site.far().filter(|far| far.phone() == phone) {
            far.lose();
        }
        drop(phones);
        // Its conversation carries on until idle, as a closed window's does.
        locked(&self.windows).remove(&label(phone));
        let _ = self.wake.send(());
        if unasked {
            (self.told)(Changed::Phones);
        }
    }

    fn asked(&self, phone: &Phone, what: &str, args: Value) -> Result<Answer, String> {
        let done = |()| Answer::Value(Value::Null);
        if settings::needs_leave(what, &args) && !phone.settings {
            return Err("this phone may not change settings: allow it on the computer, under Settings, Phone".into());
        }
        if OWNERS.contains(&what) && !phone.owner {
            return Err(format!("a phone cannot do that ({what})"));
        }
        match what {
            "servers" => Ok(Answer::Value(json!(locked(&self.engine).servers()))),
            "save_server" | "delete_server" | "add_agent" | "delete_agent" => {
                let changed = settings::set_up(&mut locked(&self.engine), what, &args);
                let _ = self.wake.send(());
                (self.told)(Changed::Settings);
                changed.map(|name| Answer::Value(json!(name)))
            }
            "take_setup" => {
                let (setup, host) = (arg(&args, "setup")?, arg::<String>(&args, "host")?);
                let line = settings::take_over(&mut locked(&self.engine), &setup, &host);
                let _ = self.wake.send(());
                line.map(Answer::Value)
            }
            "delete" => {
                let id = arg(&args, "id")?;
                let mut engine = locked(&self.engine);
                known(&engine, id)?;
                engine.delete(id);
                let gone = known(&engine, id).is_err();
                drop(engine);
                let _ = self.wake.send(());
                gone.then(|| done(())).ok_or_else(|| "it could not be deleted".into())
            }
            // The list.
            "open" => {
                let id = arg(&args, "id")?;
                self.open(phone, |engine| {
                    known(engine, id)?;
                    Ok(engine.open_aside(Some(id)))
                })
                .map(done)
            }
            "new" => self.open(phone, |engine| Ok(engine.open_aside(None))).map(done),
            "new_like" => {
                let id = arg(&args, "id")?;
                self.open(phone, |engine| {
                    known(engine, id)?;
                    Ok(engine.like_aside(id))
                })
                .map(done)
            }
            "leave" => {
                locked(&self.engine).hang_up(phone.id, None);
                locked(&self.windows).remove(&label(phone.id));
                let _ = self.wake.send(());
                Ok(done(()))
            }
            "search" => {
                let typed: String = arg(&args, "typed")?;
                let folder = locked(&self.engine).folder();
                let hits = history::search(&folder, &typed);
                Ok(Answer::Value(serde_json::to_value(hits).unwrap_or_default()))
            }
            "export" => {
                let (id, format) = (arg::<u64>(&args, "id")?, arg::<history::Format>(&args, "format")?);
                let (folder, name, me) = {
                    let engine = locked(&self.engine);
                    let kept = engine.history.iter().find(|kept| kept.id == id).ok_or("that conversation is gone")?;
                    (engine.folder(), history::export_name(kept, format), engine.config.me())
                };
                let text = said(history::export_text(&folder, id, format, &me))?;
                Ok(Answer::Value(json!({ "name": name, "text": text })))
            }
            "rename" | "archive" => {
                let id = arg(&args, "id")?;
                let mut engine = locked(&self.engine);
                if what == "rename" {
                    engine.rename(id, &arg::<String>(&args, "title")?);
                } else {
                    engine.archive(id, arg(&args, "archived")?);
                }
                drop(engine);
                let _ = self.wake.send(());
                Ok(done(()))
            }
            "set_folder" | "set_tags" | "pin" => {
                let id = arg(&args, "id")?;
                let mut engine = locked(&self.engine);
                known(&engine, id)?;
                match what {
                    "set_folder" => engine.file_under(id, &arg::<String>(&args, "folder")?),
                    "set_tags" => engine.tag(id, &arg::<Vec<String>>(&args, "tags")?),
                    _ => engine.pin(id, arg(&args, "pinned")?),
                }
                drop(engine);
                let _ = self.wake.send(());
                Ok(done(()))
            }
            "snippets" => {
                let snippets = locked(&self.engine).config.snippets.clone();
                Ok(Answer::Value(serde_json::to_value(snippets).unwrap_or_default()))
            }
            // The conversation it shows.
            "say" => {
                let (to, text) = (arg::<Vec<String>>(&args, "to")?, arg::<String>(&args, "text")?);
                let answer = arg(&args, "answer")?;
                said(self.with(phone, |engine| engine.command(&to, &text, answer))?).map(done)
            }
            "send_now" => {
                let index = arg(&args, "index")?;
                self.with(phone, |engine| engine.send_now(index)).map(done)
            }
            "unqueue" => {
                let index = arg(&args, "index")?;
                self.with(phone, |engine| engine.recall(index)).map(|text| Answer::Value(json!(text)))
            }
            "retry" => {
                let index = arg(&args, "index")?;
                said(self.with(phone, |engine| unchanged(engine, &args).map(|()| engine.retry(index)))?).map(done)
            }
            "react" => {
                let (index, emoji) = (arg(&args, "index")?, arg::<String>(&args, "emoji")?);
                let react = |engine: &mut Engine| unchanged(engine, &args).and_then(|()| engine.react(index, &emoji));
                said(self.with(phone, react)?).map(done)
            }
            "cut" => self.with(phone, Engine::cut).map(done),
            // A call, with this phone's microphone and speaker.
            "start_call" => {
                let link = locked(&self.phones.links).get(&phone.id).cloned().ok_or("not connected")?;
                // An older app does not say.
                let over = args["talk_over"].as_bool().unwrap_or(false);
                self.with(phone, |engine| {
                    engine.start_call_on(Far::new(phone.id, &phone.name, link.way()), over);
                    if engine.calling() && engine.call_on(phone.id) {
                        return Ok(done(()));
                    }
                    Err(if engine.here.turns.seats().is_empty() {
                        "add a seat first"
                    } else if engine.mic == Mic::Broken {
                        "speech recognition does not work on the computer: restart the app there"
                    } else {
                        "Voice is off on the computer, under Settings, Plugins"
                    }
                    .to_string())
                })?
            }
            "end_call" => {
                locked(&self.engine).hang_up(phone.id, None);
                let _ = self.wake.send(());
                Ok(done(()))
            }
            "set_mic" | "set_sound" => {
                let on = arg(&args, "on")?;
                self.with(phone, |engine| {
                    // Another call's switches are not this phone's.
                    if !engine.call_on(phone.id) {
                        return Err("no call is on this phone".to_string());
                    }
                    if what == "set_mic" {
                        engine.set_mic(on)
                    } else {
                        engine.set_sound(on)
                    }
                    Ok(done(()))
                })?
            }
            "unattach" => {
                let index = arg(&args, "index")?;
                self.with(phone, |engine| engine.unattach(index)).map(done)
            }
            "picture" => {
                let name: String = arg(&args, "name")?;
                let path = self.with(phone, |engine| engine.file_path(&name))?.ok_or("that file is gone")?;
                picture(&path).map(Answer::Bytes)
            }
            "file" => {
                let name: String = arg(&args, "name")?;
                let path = self.with(phone, |engine| engine.file_path(&name))?.ok_or("that file is gone")?;
                said(std::fs::read(path)).map(Answer::Bytes)
            }
            "add_seat" => {
                let name: String = arg(&args, "name")?;
                self.with(phone, |engine| settings::add(engine, &name))?.map(done)
            }
            // The conversation's settings.
            "talk_settings" => self.with(phone, |engine| settings::talk(engine)).map(Answer::Value),
            "set_brief" => {
                let text: String = arg(&args, "text")?;
                self.with(phone, |engine| settings::set_brief(engine, &text))?.map(done)
            }
            "set_mode" => {
                let (name, on) = (arg::<String>(&args, "name")?, arg(&args, "on")?);
                self.with(phone, |engine| settings::set_mode(engine, &name, on))?.map(done)
            }
            "set_flow" => {
                let flow = arg(&args, "flow")?;
                self.with(phone, |engine| engine.set_flow(flow)).map(done)
            }
            "edit_seat" => {
                let name: String = arg(&args, "name")?;
                let named = self.with(phone, |engine| settings::edit_seat(engine, &name, &args["changes"]));
                (self.told)(Changed::Settings);
                named?.map(|name| Answer::Value(name.into()))
            }
            "order_seats" => {
                let names: Vec<String> = arg(&args, "names")?;
                self.with(phone, |engine| engine.order(&names)).map(done)
            }
            "join" => {
                let name: String = arg(&args, "name")?;
                self.with(phone, |engine| settings::join(engine, &name))?.map(done)
            }
            "take_out" => {
                let name: String = arg(&args, "name")?;
                self.with(phone, |engine| engine.leave(&name)).map(done)
            }
            "set_connector" => {
                let (name, on) = (arg::<String>(&args, "name")?, arg(&args, "on")?);
                self.with(phone, |engine| settings::set_connector(engine, &name, on))?.map(done)
            }
            "models" => {
                let (name, agent) = (arg::<String>(&args, "name")?, arg(&args, "agent")?);
                let seat = if agent {
                    settings::seat_named(&locked(&self.engine), &name, true)?
                } else {
                    self.with(phone, |engine| settings::seat_named(engine, &name, false))??
                };
                self.models(&seat).map(Answer::Value)
            }
            // The app's settings, for a phone that may change them: see `needs_leave`.
            "settings" => Ok(Answer::Value(settings::app(&locked(&self.engine)))),
            "setup" | "setup_keys" => {
                let keys = what == "setup_keys";
                if keys {
                    self.may_have_keys(phone)?;
                }
                let config = locked(&self.engine).config.clone();
                said(backup::hand_over(&config, keys)).map(|setup| Answer::Value(json!(setup)))
            }
            "set_settings" | "edit_agent" | "save_kept" | "delete_kept" => {
                let changed = settings::change_app(&mut locked(&self.engine), what, args);
                let _ = self.wake.send(());
                (self.told)(Changed::Settings);
                changed.map(|name| Answer::Value(json!(name)))
            }
            "run_task" if !phone.tasks => {
                Err("this phone may not start code work: allow it on the computer, under Settings, Phone".into())
            }
            "run_task" => {
                let index = arg(&args, "index")?;
                said(self.with(phone, |engine| unchanged(engine, &args).map(|()| engine.run_task(index)))?).map(done)
            }
            "drop_task" => {
                let index = arg(&args, "index")?;
                said(self.with(phone, |engine| unchanged(engine, &args).map(|()| engine.drop_task(index)))?).map(done)
            }
            _ => Err(format!("a phone cannot do that ({what})")),
        }
    }

    fn slow(&self, what: &str) -> bool {
        // A CLI or a server is asked, or the user.
        ["models", "setup_keys"].contains(&what)
    }

    fn file(&self, phone: &Phone, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let upload = said(attach::upload(name, bytes))?;
        self.with(phone, |engine| engine.attach(upload))?
    }

    fn sound(&self, phone: u64, sound: Sound) {
        // Not through the engine, which may be busy: a gap would be heard.
        let Some(far) = self.phones.site.far().filter(|far| far.phone() == phone) else { return };
        match sound {
            Sound::Heard(pcm) => far.heard(pcm),
            Sound::Played(run, samples) => far.played(run, samples),
        }
    }

    fn changed(&self) {
        (self.told)(Changed::Phones);
    }
}

/// The loudness the bars show. It falls a step a frame: a burst of events must not make it fall faster.
pub struct Meter {
    level: f32,
    at: Instant,
}

impl Default for Meter {
    fn default() -> Self {
        Meter { level: 0.0, at: Instant::now() }
    }
}

impl Meter {
    pub fn now(&mut self, engine: &Engine) -> f32 {
        if self.at.elapsed() >= FRAME {
            (self.level, self.at) = (engine.meter(self.level), Instant::now());
        }
        self.level
    }
}

/// What a phone is to have now.
pub type Frame = (u64, Link, Value, Option<Activity>);

/// What each connected phone is to have.
pub fn frames(engine: &mut Engine, windows: &mut HashMap<String, Key>, phones: &Phones, meter: f32) -> Vec<Frame> {
    // One deleted under a phone leaves it at its list; a window gets a new one.
    windows.retain(|label, key| !is_phone(label) || engine.conversation(*key).is_some());
    let mut frames = Vec::new();
    for (id, link) in phones.connected() {
        let Some(key) = windows.get(&label(id)).copied() else {
            frames.push((id, link, home(engine), None));
            continue;
        };
        engine.show(key);
        frames.push((id, link, shown(engine, &view::view(engine, &[]), id), Some(engine.activity(meter))));
    }
    frames
}

/// What each phone was last sent.
#[derive(Default)]
pub struct Sent(HashMap<u64, Told>);

impl Sent {
    /// Send the phones what changed for them. Whether the bars of one move.
    pub fn send(&mut self, frames: Vec<Frame>) -> bool {
        self.0.retain(|id, _| frames.iter().any(|(there, ..)| there == id));
        let mut moving = false;
        for (id, link, state, bars) in frames {
            moving |= bars.is_some_and(|bars| bars.moving);
            self.0.entry(id).or_default().tell(&link, state, bars);
        }
        moving
    }
}

/// Tick the engine and keep the phones told, for a program without windows, until the door is let go
/// of. `woken` hears of the door's `wake` and of the engine's.
pub fn run(door: Weak<Door>, woken: Receiver<()>) {
    let (mut sent, mut meter, mut wait) = (Sent::default(), Meter::default(), FRAME);
    loop {
        if woken.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        while woken.try_recv().is_ok() {}
        let Some(door) = door.upgrade() else { return };
        let (frames, quiet, listening, news) = {
            let mut engine = locked(&door.engine);
            let mut windows = locked(&door.windows);
            let shown: Vec<Key> = windows.values().copied().collect();
            let quiet = engine.tick(&shown);
            let level = meter.now(&engine);
            let news = std::mem::take(&mut engine.news);
            (frames(&mut engine, &mut windows, &door.phones, level), quiet, engine.mic_open(), news)
        };
        let moving = sent.send(frames) || listening;
        if !news.is_empty() {
            (door.told)(Changed::News(news));
        }
        wait = if moving { FRAME } else { quiet.unwrap_or(Duration::from_secs(1)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_never_taken_for_a_window() {
        assert!(is_phone(&label(3)));
        assert!(!is_phone("main") && !is_phone("conv-3"));
    }

    #[test]
    fn arguments_are_asked_for_by_name() {
        let args = json!({ "id": 5, "title": "x" });
        assert_eq!(arg::<u64>(&args, "id"), Ok(5));
        assert!(arg::<u64>(&args, "title").is_err());
        assert!(arg::<u64>(&args, "other").is_err());
        assert!(arg::<u64>(&Value::Null, "id").is_err());
    }
}
