//! What a phone may do, and what it is sent. The server itself is `roundtable::remote`.
//!
//! A phone is like a window: it shows one conversation, under the label `phone-<id>` in
//! `Windows`, or none while it shows the list. Unlike a window it may show one that is on
//! screen here too. What it may ask for is the list in `asked`, and nothing else: no settings,
//! files, terminals or keys.

use crate::view::{self, View};
use crate::{Call, conversation, locked, said};
use roundtable::attach;
use roundtable::engine::{Activity, Engine, Key};
use roundtable::history;
use roundtable::remote::{self, Answer, Host, Link, Phone, Remote, Shown};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// How a phone's label starts: no window's does.
const LABEL: &str = "phone-";

pub fn label(phone: u64) -> String {
    format!("{LABEL}{phone}")
}

pub fn is_phone(label: &str) -> bool {
    label.starts_with(LABEL)
}

/// The phones connected now.
#[derive(Default)]
pub struct Phones(Mutex<HashMap<u64, Link>>);

impl Phones {
    pub fn connected(&self) -> Vec<(u64, Link)> {
        locked(&self.0).iter().map(|(id, link)| (*id, link.clone())).collect()
    }
}

/// The fields of `View` a phone draws. The others are about this computer: its windows, folders,
/// connectors and how things look here.
const DRAWN: &[&str] = &[
    "status",
    "live",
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
];

/// What a phone showing a conversation has.
pub fn shown(view: &View) -> Value {
    let mut all = serde_json::to_value(view).unwrap_or_default();
    if let Some(fields) = all.as_object_mut() {
        fields.retain(|key, _| DRAWN.contains(&key.as_str()));
    }
    all
}

/// What a phone showing the list has.
pub fn home(engine: &Engine) -> Value {
    json!({ "history": view::listed(engine, &[]), "me": (engine.config.me(), engine.config.colour) })
}

/// What a phone was last sent, and over which connection: a new one has nothing yet.
#[derive(Default)]
pub struct Told {
    session: u64,
    state: Value,
    bars: Option<Activity>,
}

impl Told {
    pub fn tell(&mut self, link: &Link, state: Value, bars: Option<Activity>) {
        if self.session != link.session {
            *self = Told { session: link.session, ..Told::default() };
        }
        if let Some(changed) = remote::changes(&self.state, &state) {
            link.send(&json!({ "state": changed }));
            self.state = state;
        }
        if bars != self.bars {
            link.send(&json!({ "level": bars }));
            self.bars = bars;
        }
    }
}

/// An argument of a request.
fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args[name].clone()).map_err(|_| format!("{name} is missing or wrong"))
}

/// The app, as the server knows it.
pub struct Door(pub AppHandle);

impl Door {
    fn call(&self) -> State<'_, Call> {
        self.0.state()
    }

    /// Do something to the conversation the phone shows, as `Call::with` does for a window.
    fn with<T>(&self, phone: &Phone, change: impl FnOnce(&mut Engine) -> T) -> Result<T, String> {
        let call = self.call();
        let mut engine = locked(&call.engine);
        let key = locked(&call.windows).get(&label(phone.id)).copied();
        if !key.is_some_and(|key| engine.focus(key)) {
            return Err("no conversation is open".into());
        }
        let out = change(&mut engine);
        locked(&call.windows).insert(label(phone.id), engine.here.key);
        drop(engine);
        let _ = call.wake.send(());
        Ok(out)
    }

    /// Show the phone a conversation, saved or new, beside whatever the windows show.
    fn open(&self, phone: &Phone, find: impl FnOnce(&mut Engine) -> Result<Key, String>) -> Result<(), String> {
        let call = self.call();
        let mut engine = locked(&call.engine);
        let key = find(&mut engine)?;
        // Before the engine is let go, or the next tick would close it as idle.
        locked(&call.windows).insert(label(phone.id), key);
        drop(engine);
        let _ = call.wake.send(());
        Ok(())
    }
}

/// Whether conversation `id` is one that is kept.
fn known(engine: &Engine, id: u64) -> Result<(), String> {
    engine.history.iter().any(|kept| kept.id == id).then_some(()).ok_or_else(|| "that conversation is gone".into())
}

impl Host for Door {
    fn came(&self, phone: &Phone, link: Link) {
        let call = self.call();
        // It starts at the list, whatever an older connection of it showed.
        locked(&call.windows).remove(&label(phone.id));
        locked(&call.phones.0).insert(phone.id, link);
        let _ = call.wake.send(());
    }

    fn gone(&self, phone: u64, session: u64) {
        let call = self.call();
        let mut phones = locked(&call.phones.0);
        if phones.get(&phone).is_none_or(|link| link.session != session) {
            return;
        }
        phones.remove(&phone);
        drop(phones);
        // Its conversation carries on until idle, as a closed window's does.
        locked(&call.windows).remove(&label(phone));
        let _ = call.wake.send(());
    }

    fn asked(&self, phone: &Phone, what: &str, args: Value) -> Result<Answer, String> {
        let done = |()| Answer::Value(Value::Null);
        match what {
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
                let call = self.call();
                locked(&call.windows).remove(&label(phone.id));
                let _ = call.wake.send(());
                Ok(done(()))
            }
            "search" => {
                let typed: String = arg(&args, "typed")?;
                let folder = locked(&self.call().engine).folder();
                let hits = history::search(&folder, &typed);
                Ok(Answer::Value(serde_json::to_value(hits).unwrap_or_default()))
            }
            "rename" | "archive" => {
                let id = arg(&args, "id")?;
                let call = self.call();
                let mut engine = locked(&call.engine);
                if what == "rename" {
                    engine.rename(id, &arg::<String>(&args, "title")?);
                } else {
                    engine.archive(id, arg(&args, "archived")?);
                }
                drop(engine);
                let _ = call.wake.send(());
                Ok(done(()))
            }
            "snippets" => {
                let snippets = locked(&self.call().engine).config.snippets.clone();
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
                self.with(phone, |engine| engine.retry(index)).map(done)
            }
            "cut" => self.with(phone, Engine::cut).map(done),
            "unattach" => {
                let index = arg(&args, "index")?;
                self.with(phone, |engine| engine.unattach(index)).map(done)
            }
            "picture" => {
                let name: String = arg(&args, "name")?;
                let path = self.with(phone, |engine| engine.file_path(&name))?.ok_or("that file is gone")?;
                conversation::picture_bytes(&path).map(Answer::Bytes)
            }
            "add_seat" => {
                let name: String = arg(&args, "name")?;
                self.with(phone, |engine| engine.add(&name)).map(done)
            }
            "run_task" if !phone.tasks => {
                Err("this phone may not start code work: allow it on the computer, under Settings, Phone".into())
            }
            "run_task" => {
                let index = arg(&args, "index")?;
                self.with(phone, |engine| engine.run_task(index)).map(done)
            }
            "drop_task" => {
                let index = arg(&args, "index")?;
                self.with(phone, |engine| engine.drop_task(index)).map(done)
            }
            _ => Err(format!("a phone cannot do that ({what})")),
        }
    }

    fn file(&self, phone: &Phone, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let upload = said(attach::upload(name, bytes))?;
        self.with(phone, |engine| engine.attach(upload))?
    }

    fn changed(&self) {
        // Every window's settings may be open; what they show they ask for (`phones`).
        let _ = self.0.emit("phones", ());
    }
}

/// Have the server follow the settings. Not on the thread that asks: phones that are cut off are
/// waited for a moment, and need the engine.
pub fn follow(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let phone = locked(&app.state::<Call>().engine).config.phone.clone();
        app.state::<Remote>().serve(&phone);
    });
}

/// What the Phone page shows.
#[tauri::command]
pub fn phones(remote: State<Remote>) -> Shown {
    remote.shown()
}

/// Show a code to pair a phone with, or put it away.
#[tauri::command(async)]
pub fn phone_pair(remote: State<Remote>, on: bool) -> Result<(), String> {
    if on {
        return said(remote.pair());
    }
    remote.unpair();
    Ok(())
}

/// Let the phone that waits in, or not.
#[tauri::command]
pub fn phone_allow(remote: State<Remote>, yes: bool) {
    remote.allow(yes)
}

/// Whether a phone may start work handed to a code agent.
#[tauri::command(async)]
pub fn phone_tasks(remote: State<Remote>, id: u64, on: bool) -> Result<(), String> {
    said(remote.let_run(id, on))
}

#[tauri::command(async)]
pub fn phone_forget(remote: State<Remote>, id: u64) -> Result<(), String> {
    said(remote.forget(id))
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
