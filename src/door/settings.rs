//! What a phone may see and change of the settings: a conversation's, and the app's where the user
//! allowed that phone.
//!
//! A phone sends only what it changes, by name, and each name must be on a list here. So it never
//! sets where a seat's replies come from, and never sees keys, folders, plugins or the phones themselves.
//! `setup` alone tells of the servers, for the engine on the phone, and without their keys; `setup_keys` with them,
//! once the user has said yes to it on the computer, each time.

use crate::backup::{self, Setup};
use crate::config::{self, Agent, Config, Format, Preset, Seat, Server, Snippet};
use crate::engine::Engine;
use crate::plugin;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// What a phone may change of a seat in a conversation.
const SEAT: &[&str] = &["name", "colour", "model", "thinking", "voice", "speed", "instructions", "files"];
/// And of an agent in the settings.
const AGENT: &[&str] = &["name", "colour", "model", "thinking", "voice", "speed", "instructions", "files", "enabled"];
/// What it may see and change of the app's own settings.
const APP: &[&str] = &[
    "name",
    "picture",
    "colour",
    "about",
    "instructions",
    "reply_language",
    "until_tagged",
    "next_by",
    "fair_rotation",
    "whispers",
    "open_notes",
    "tell_time",
    "reply_cap",
    "max_seats",
    "request_timeout_secs",
    "show_thinking",
    "show_usage",
    "auto",
];
/// Commands about the app's settings: for a phone the user allowed that.
const APP_COMMANDS: &[&str] =
    &["settings", "setup", "setup_keys", "set_settings", "edit_agent", "save_kept", "delete_kept"];

const MAX_INSTRUCTIONS: usize = 8_000;
const MAX_ABOUT: usize = 2_000;
const MAX_WORD: usize = 200;
/// As the sliders on the page have them.
const SPEED: std::ops::RangeInclusive<f64> = 0.7..=1.5;
const TIMEOUT_SECS: std::ops::RangeInclusive<u64> = 10..=180;

/// Whether `what` is for a phone that may change the app's settings alone. The models of an agent
/// are; those of a seat in the conversation are not.
pub fn needs_leave(what: &str, args: &Value) -> bool {
    APP_COMMANDS.contains(&what) || (what == "models" && args["agent"] != false)
}

/// `was` with these changes, each of them to a field in `may`. Of a group of settings only what is sent changes.
fn patched<T: Serialize + DeserializeOwned>(was: &T, changes: &Value, may: &[&str]) -> Result<T, String> {
    let changes = changes.as_object().ok_or("changes are missing")?;
    let mut all = serde_json::to_value(was).map_err(|e| e.to_string())?;
    for (name, value) in changes {
        if !may.contains(&name.as_str()) {
            return Err(format!("a phone cannot change {name}"));
        }
        match (&mut all[name], value) {
            (Value::Object(there), Value::Object(new)) => there.extend(new.clone()),
            (there, new) => *there = new.clone(),
        }
    }
    serde_json::from_value(all).map_err(|_| "a value is wrong".into())
}

fn short(value: &Value, most: usize, what: &str) -> Result<(), String> {
    let long = value.as_str().is_some_and(|text| text.chars().count() > most);
    if long { Err(format!("{what} is too long: {most} characters at most")) } else { Ok(()) }
}

fn within(value: &Value, range: std::ops::RangeInclusive<u64>, what: &str) -> Result<(), String> {
    let fits = value.is_null() || value.as_u64().is_some_and(|n| range.contains(&n));
    if fits { Ok(()) } else { Err(format!("{what} goes from {} to {}", range.start(), range.end())) }
}

/// The levels of thinking a seat's model can be told, as `levelsOf` in `settings.js` has them:
/// keep the two together.
fn levels(agent: Agent, format: Format) -> Vec<&'static str> {
    let cli = Agent::SEATED.contains(&agent);
    let more = cli || format != Format::Chat;
    let mut all = vec![""];
    if !cli && format != Format::Messages {
        all.push("none");
    }
    all.extend(["low", "medium", "high"]);
    if more {
        all.push("xhigh");
    }
    if more && agent != Agent::Grok {
        all.push("max");
    }
    all
}

/// A seat with a phone's changes. Only what is changed is checked: what a file has stays.
fn seat_with(was: &Seat, changes: &Value, may: &[&str], voices: &[String], levels: &[&str]) -> Result<Seat, String> {
    let new = patched(was, changes, may)?;
    short(&changes["instructions"], MAX_INSTRUCTIONS, "The text")?;
    short(&changes["model"], MAX_WORD, "The model's name")?;
    // It ends up on a CLI's command line, where it must not be taken for a flag.
    if !changes["model"].is_null() && (new.model.trim().starts_with('-') || new.model.chars().any(char::is_control)) {
        return Err("that is no model's name".into());
    }
    if !changes["name"].is_null() && config::plain_name(&new.name).is_empty() {
        return Err("a name needs a letter or a digit".into());
    }
    if changes["voice"].is_string() && !voices.contains(&new.voice) {
        return Err("there is no such voice".into());
    }
    if changes["thinking"].is_string() && !levels.contains(&new.thinking.as_str()) {
        return Err("its model does not take that level of thinking".into());
    }
    if !changes["speed"].is_null() && !changes["speed"].as_f64().is_some_and(|speed| SPEED.contains(&speed)) {
        return Err("a voice's speed goes from 0.7 to 1.5".into());
    }
    Ok(Seat { model: new.model.trim().to_string(), ..new })
}

/// The app's settings with a phone's changes.
fn app_with(config: &Config, changes: &Value) -> Result<Config, String> {
    let new = patched(config, changes, APP)?;
    short(&changes["instructions"], MAX_INSTRUCTIONS, "The text")?;
    short(&changes["about"], MAX_ABOUT, "The text")?;
    short(&changes["reply_language"], MAX_WORD, "The language")?;
    within(&changes["reply_cap"], 1..=config::MAX_REPLY_CAP.into(), "The reply cap")?;
    within(&changes["max_seats"], 1..=config::MAX_SEATS_LIMIT as u64, "The number of seats")?;
    within(&changes["request_timeout_secs"], TIMEOUT_SECS, "The time for a reply")?;
    let voices = config.voices();
    if new.auto.excluded.iter().any(|voice| !voices.contains(voice) && !config.auto.excluded.contains(voice)) {
        return Err("there is no such voice".into());
    }
    Ok(new)
}

/// A preset or snippet as a phone sends it, and the one it is about: its place, and what the phone
/// had there, since two may share a name.
#[derive(Deserialize)]
struct Kept {
    kind: String,
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    was: Value,
    #[serde(default)]
    item: Value,
}

/// Put a preset or snippet in its place, last without one, or take it out.
fn keep<T: Serialize + DeserializeOwned>(list: &mut Vec<T>, asked: &Kept, delete: bool) -> Result<(), String> {
    if let Some(at) = asked.index {
        let same = list.get(at).and_then(|item| serde_json::to_value(item).ok()).is_some_and(|now| now == asked.was);
        if !same {
            return Err("that was changed meanwhile: look at it again".into());
        }
        if delete {
            list.remove(at);
            return Ok(());
        }
    } else if delete {
        return Err("index is missing or wrong".into());
    }
    short(&asked.item["name"], MAX_WORD, "The name")?;
    short(&asked.item["text"], MAX_INSTRUCTIONS, "The text")?;
    if asked.item["name"].as_str().is_none_or(|name| name.trim().is_empty()) {
        return Err("it needs a name".into());
    }
    let item = serde_json::from_value(asked.item.clone()).map_err(|_| "a value is wrong")?;
    match asked.index {
        Some(at) => list[at] = item,
        None => list.push(item),
    }
    Ok(())
}

fn kept_with(config: &Config, args: Value, delete: bool) -> Result<Config, String> {
    let asked: Kept = serde_json::from_value(args).map_err(|_| "kind is missing or wrong")?;
    let mut new = config.clone();
    match asked.kind.as_str() {
        "preset" => keep::<Preset>(&mut new.presets, &asked, delete)?,
        "snippet" => keep::<Snippet>(&mut new.snippets, &asked, delete)?,
        _ => return Err("kind is missing or wrong".into()),
    }
    Ok(new)
}

/// The fields of `whole` a phone may see.
fn only(whole: &impl Serialize, may: &[&str]) -> Map<String, Value> {
    let all = serde_json::to_value(whole).unwrap_or_default();
    // What a file leaves out when empty is said to be empty.
    may.iter().map(|name| (name.to_string(), all.get(*name).cloned().unwrap_or_else(|| "".into()))).collect()
}

fn levels_of(engine: &Engine, seat: &Seat) -> Vec<&'static str> {
    levels(seat.agent, engine.server_of(seat).map(|server| server.api).unwrap_or_default())
}

/// Whether a seat that names no model has one all the same: a CLI has its own, a server only what its table names.
fn has_default(engine: &Engine, seat: &Seat) -> bool {
    let named = || engine.server_of(seat).is_some_and(|server| !server.model.trim().is_empty());
    Agent::SEATED.contains(&seat.agent) || named()
}

fn drawn(engine: &Engine, seat: &Seat, may: &[&str]) -> Map<String, Value> {
    let mut fields = only(seat, may);
    // A file of settings leaves it out when it is off.
    fields.insert("files".into(), seat.files.into());
    fields.insert("agent".into(), seat.agent.name().into());
    fields.insert("icon".into(), seat.icon().into());
    fields.insert("levels".into(), levels_of(engine, seat).into());
    fields.insert("has_default".into(), has_default(engine, seat).into());
    fields.insert("plays".into(), engine.played_by(seat).into());
    fields
}

/// What a phone's page about the conversation it shows needs besides its state.
pub fn talk(engine: &Engine) -> Value {
    let config = &engine.config;
    let seat = |seat: &Seat| {
        let mut fields = drawn(engine, seat, SEAT);
        fields.insert("fixed".into(), engine.here.turns.names(seat.who()).into());
        fields
    };
    json!({
        "seats": engine.here.cast.iter().map(seat).collect::<Vec<_>>(),
        "voices": config.voices(),
        "voice": plugin::is_on(config, "voice"),
        // To pick one at random from: for a female voice, then for a male one.
        "names": [config::FEMALE_NAMES, config::MALE_NAMES],
        "memories": plugin::is_on(config, plugin::memories::ID),
        "presets": config.presets,
        "app": {
            "until_tagged": config.until_tagged,
            "next_by": config.next_by,
            "fair": config.fair_rotation,
            "whispers": config.whispers,
            "open_notes": config.open_notes,
            "tag_space": config.tag_space,
        },
    })
}

/// The app's settings as a phone that may change them sees them.
pub fn app(engine: &Engine) -> Value {
    let config = &engine.config;
    json!({
        "app": only(config, APP),
        "account": Config { name: String::new(), ..config.clone() }.me(),
        "max_reply_cap": config::MAX_REPLY_CAP,
        "max_seats_limit": config::MAX_SEATS_LIMIT,
        "agents": config.seats.iter().map(|seat| drawn(engine, seat, AGENT)).collect::<Vec<_>>(),
        "voices": config.voices(),
        "voice": plugin::is_on(config, "voice"),
        "presets": config.presets,
        "snippets": config.snippets,
    })
}

/// Turn one of the conversation's ways on or off: none, for those that can, is as in the settings.
pub fn set_mode(engine: &mut Engine, name: &str, on: Option<bool>) -> Result<(), String> {
    match (name, on) {
        ("character", Some(on)) => engine.set_character(on),
        ("actions", Some(on)) => engine.set_actions(on),
        ("past", Some(on)) => engine.set_past(on),
        ("memories", Some(on)) => engine.set_memories(on),
        ("fair", on) => engine.set_fair(on),
        ("whispers", on) => engine.set_whispers(on),
        ("open_notes", on) => engine.set_open_notes(on),
        ("tag_space", on) => engine.set_tag_space(on),
        _ => return Err("name is missing or wrong".into()),
    }
    Ok(())
}

/// Word the instructions for the conversation.
pub fn set_brief(engine: &mut Engine, text: &str) -> Result<(), String> {
    short(&text.into(), MAX_INSTRUCTIONS, "The text")?;
    engine.brief(text);
    Ok(())
}

/// Change a seat of the conversation, by name. Returns what it is called now.
pub fn edit_seat(engine: &mut Engine, name: &str, changes: &Value) -> Result<String, String> {
    let at = engine.here.cast.iter().position(|seat| seat.name == name).ok_or("that seat is not here any more")?;
    let was = &engine.here.cast[at];
    let new = seat_with(was, changes, SEAT, &engine.config.voices(), &levels_of(engine, was))?;
    if new.name != was.name && engine.here.turns.names(was.who()) {
        return Err(format!("{name} has spoken or been spoken to, so its name stays"));
    }
    let wanted = config::plain_name(&new.name);
    let mut cast = engine.here.cast.clone();
    cast[at] = new;
    let named = engine.edit(cast).swap_remove(at);
    if named == wanted { Ok(named) } else { Err(format!("the name {wanted} is taken")) }
}

/// Add a seat to the conversation: one who left it, as it was, or else a copy of the agent of that name.
pub fn add(engine: &mut Engine, name: &str) -> Result<(), String> {
    let seats = engine.here.turns.seats();
    // Asked first: the engine would keep it as one who left.
    if seats.len() >= engine.config.max_seats {
        return Err(format!("{name} was not added: the conversation is full"));
    }
    let (before, here) = (seats.len(), seats.iter().any(|who| who.name() == name));
    if !here && engine.here.cast.iter().any(|seat| seat.name == name) {
        return join(engine, name);
    }
    engine.add(name);
    let added = engine.here.turns.seats().len() > before;
    added.then_some(()).ok_or_else(|| format!("{name} was not added: there is no such agent any more"))
}

/// Bring somebody who left back.
pub fn join(engine: &mut Engine, name: &str) -> Result<(), String> {
    engine.join(name);
    let here = engine.here.turns.seats().iter().any(|who| who.name() == name);
    here.then_some(()).ok_or_else(|| "it cannot come back: the conversation is full, or it is gone".into())
}

/// Turn one connector on or off in the conversation.
pub fn set_connector(engine: &mut Engine, name: &str, on: bool) -> Result<(), String> {
    if !engine.connected().iter().any(|each| each.name == name) {
        return Err("there is no such connector any more".into());
    }
    let mut now = engine.here.on.clone();
    now.retain(|each| each != name);
    now.extend(on.then(|| name.to_string()));
    engine.set_connectors(&now);
    Ok(())
}

/// Carry out a change to the app's settings. Returns, for `edit_agent`, what it is called now.
pub fn change_app(engine: &mut Engine, what: &str, args: Value) -> Result<Option<String>, String> {
    let config = &engine.config;
    let mut edited = None;
    let mut new = match what {
        "set_settings" => app_with(config, &args["changes"])?,
        "edit_agent" => {
            let name = args["name"].as_str().unwrap_or_default();
            let at = config.seats.iter().position(|seat| seat.name == name).ok_or("there is no such agent any more")?;
            let was = &config.seats[at];
            let seat = seat_with(was, &args["changes"], AGENT, &config.voices(), &levels_of(engine, was))?;
            edited = Some(at);
            let mut new = config.clone();
            new.seats[at] = seat;
            new
        }
        "save_kept" | "delete_kept" => kept_with(config, args, what == "delete_kept")?,
        _ => return Err(format!("a phone cannot do that ({what})")),
    };
    // No file says where the settings live, so what went through one does not know.
    new.base = config.base.clone();
    new.tidy();
    if !engine.apply(new) {
        return Err("it is in effect, but could not be saved".into());
    }
    Ok(edited.map(|at| engine.config.seats[at].name.clone()))
}

/// Change the servers and which agents there are, for a phone's own user. Returns the name of an agent added.
pub fn set_up(engine: &mut Engine, what: &str, args: &Value) -> Result<Option<String>, String> {
    let word = |name: &str| args[name].as_str().ok_or_else(|| format!("{name} is missing or wrong"));
    let mut new = engine.config.clone();
    match what {
        "save_server" => {
            let server: Server =
                serde_json::from_value(args["server"].clone()).map_err(|_| "server is missing or wrong")?;
            // The key itself is kept encrypted, by Android: it must not end up in the file.
            if !server.names_secrets() {
                return Err("a key is saved by its name only".into());
            }
            let mut servers = engine.servers();
            match servers.iter_mut().find(|other| !server.was.is_empty() && other.table == server.was) {
                Some(there) => *there = server,
                None if server.was.is_empty() => servers.push(server),
                None => return Err("that server is not there any more".into()),
            }
            return engine.save_servers(&servers).map(|()| None);
        }
        "delete_server" => {
            let table = word("table")?;
            let mut servers = engine.servers();
            servers.retain(|server| server.table != table);
            engine.save_servers(&servers)?;
            new.seats.retain(|seat| seat.provider != table);
        }
        "add_agent" => {
            let table = word("server")?;
            let fresh = engine.fresh_seats();
            let of = fresh.iter().find(|seat| seat.provider == table);
            // One called as an agent is, such as [gemini], is that agent's.
            let seat = of.or_else(|| fresh.iter().find(|seat| seat.agent.key() == table));
            if !engine.servers().iter().any(|server| server.table == table) {
                return Err("that server is not there any more".into());
            }
            new.seats.push(Seat { provider: table.into(), ..seat.ok_or("no agent can be made for it")?.clone() });
        }
        "delete_agent" => {
            let name = word("name")?;
            new.seats.retain(|seat| seat.name != name);
        }
        _ => return Err(format!("a phone cannot do that ({what})")),
    }
    if !engine.apply(new) {
        return Err("it is in effect, but could not be saved".into());
    }
    Ok((what == "add_agent").then(|| engine.config.seats.last().map(|seat| seat.name.clone())).flatten())
}

/// Take over the servers and agents a computer answered `setup` or `setup_keys` with, for a phone's own user. Returns a
/// line that says what came, and the names of the keys that are used here: the app keeps those.
pub fn take_over(engine: &mut Engine, setup: &Setup, host: &str) -> Result<Value, String> {
    if !setup.secrets.is_empty() {
        return Err("a key is given by its name only".into());
    }
    let taken = backup::take_over(&engine.config, setup, host);
    let (config, taken) = match taken {
        Ok((mut taken, filled)) => (taken.config.take(), Ok((taken, filled))),
        Err(e) => (None, Err(format!("{e:#}"))),
    };
    // What was written before something failed is there all the same.
    engine.restored(config);
    let (taken, filled) = taken?;
    let mut line = taken.line();
    match filled {
        0 => {}
        1 => line += " 1 server got its missing keys.",
        n => line += &format!(" {n} servers got their missing keys."),
    }
    let servers = engine.servers();
    if servers.iter().any(|server| server.key_unset || server.headers.iter().any(|header| header.unset)) {
        line += " Some keys are missing: type them under Servers.";
    }
    match setup.left {
        0 => {}
        1 => line += " 1 agent runs a program on the computer and stays there.",
        n => line += &format!(" {n} agents run a program on the computer and stay there."),
    }
    let names = servers
        .iter()
        .flat_map(|server| std::iter::once(&server.key_from).chain(server.headers.iter().map(|header| &header.from)));
    let names: Vec<&String> = names.filter(|name| !name.is_empty()).collect();
    Ok(json!({ "line": line, "keys": names }))
}

/// The seat a phone asks the models of: one in the conversation, or an agent in the settings. What
/// is asked is where that one's replies come from, never a server the phone names.
pub fn seat_named(engine: &Engine, name: &str, agent: bool) -> Result<Seat, String> {
    let seats = if agent { &engine.config.seats } else { &engine.here.cast };
    seats.iter().find(|seat| seat.name == name).cloned().ok_or_else(|| "that seat is not here any more".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(changes: Value, may: &[&str]) -> Result<Seat, String> {
        let was = Seat { voice: "gone".into(), speed: 3.0, ..Seat::of(Agent::Claude) };
        seat_with(&was, &changes, may, &["af_heart".into()], &levels(Agent::Claude, Format::Chat))
    }

    #[test]
    fn only_what_is_listed_can_be_changed() {
        for name in ["provider", "agent", "id", "without", "reacts", "engine", "enabled", "icon", "nothing"] {
            assert_eq!(seat(json!({ name: "x" }), SEAT), Err(format!("a phone cannot change {name}")));
        }
        assert!(!seat(json!({ "enabled": false }), AGENT).unwrap().enabled);
        assert!(
            seat(json!({ "files": true }), SEAT).unwrap().files && seat(json!({ "files": true }), AGENT).unwrap().files
        );
        assert!(seat(json!({ "files": "yes" }), SEAT).is_err());
        let config = Config::default();
        for name in ["phone", "plugins", "seat", "preset", "terminal", "base", "stt", "prompt", "ask_where"] {
            assert_eq!(app_with(&config, &json!({ name: 1 })).err(), Some(format!("a phone cannot change {name}")));
        }
        assert!(app_with(&config, &Value::Null).is_err());
    }

    #[test]
    fn a_seat_takes_what_fits_and_keeps_the_rest() {
        let new = seat(json!({ "model": " opus ", "thinking": "max", "colour": [1, 2, 3] }), SEAT).unwrap();
        assert_eq!((new.model.as_str(), new.thinking.as_str(), new.colour), ("opus", "max", [1, 2, 3]));
        // What was out of range before is not the phone's doing.
        assert_eq!((new.voice.as_str(), new.speed), ("gone", 3.0));
        assert_eq!(seat(json!({ "voice": "af_heart", "speed": 1.2 }), SEAT).unwrap().voice, "af_heart");
        for wrong in [
            json!({ "model": "--dangerously" }),
            json!({ "model": " -x" }),
            json!({ "model": "a\nb" }),
            json!({ "voice": "../x" }),
            json!({ "thinking": "none" }),
            json!({ "speed": 9 }),
            json!({ "speed": "fast" }),
            json!({ "name": "!" }),
            json!({ "colour": [1, 2] }),
            json!({ "colour": [1, 2, 300] }),
            json!({ "instructions": "a".repeat(MAX_INSTRUCTIONS + 1) }),
        ] {
            assert!(seat(wrong.clone(), SEAT).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_apps_settings_stay_in_range() {
        let config = Config::default();
        let new = app_with(&config, &json!({ "reply_cap": 7, "next_by": "quietest", "about": "Me." })).unwrap();
        assert_eq!((new.reply_cap, new.about.as_str()), (7, "Me."));
        assert_eq!(new.seats, config.seats);
        for wrong in [
            json!({ "reply_cap": 0 }),
            json!({ "max_seats": 99 }),
            json!({ "request_timeout_secs": 1 }),
            json!({ "next_by": "me" }),
            json!({ "about": "a".repeat(MAX_ABOUT + 1) }),
        ] {
            assert!(app_with(&config, &wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_added_seats_are_given_changes_one_by_one() {
        use crate::config::{Auto, Naming, Recast};
        let auto = Auto { excluded: vec!["am_gone".into()], ..Auto::default() };
        let config = Config { auto: auto.clone(), ..Config::default() };
        let new = app_with(&config, &json!({ "auto": { "when": "always", "name": "random" } })).unwrap();
        assert_eq!(new.auto, Auto { when: Recast::Always, name: Naming::Random, ..auto.clone() });
        assert_eq!(
            app_with(&new, &json!({ "auto": { "colour": true } })).unwrap().auto,
            Auto { colour: true, ..new.auto }
        );
        // One excluded before may stay, though its file is gone.
        assert!(app_with(&config, &json!({ "auto": { "excluded": ["am_gone"] } })).is_ok());
        for wrong in [json!({ "when": "often" }), json!({ "other": 1 }), json!({ "excluded": ["../x"] }), json!(true)] {
            assert!(app_with(&config, &json!({ "auto": wrong })).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_preset_is_changed_only_as_the_phone_had_it() {
        let config = Config::default();
        let first = serde_json::to_value(&config.presets[0]).unwrap();
        let item = json!({ "name": "Short", "text": "One line.", "kind": "group", "tags": ["a"] });
        let ask = |index: Value, was: &Value| json!({ "kind": "preset", "index": index, "was": was, "item": item });
        let saved = kept_with(&config, ask(json!(0), &first), false).unwrap();
        assert_eq!((saved.presets[0].name.as_str(), saved.presets.len()), ("Short", config.presets.len()));
        assert!(kept_with(&config, ask(json!(1), &first), false).is_err(), "another one is there");
        assert!(kept_with(&config, ask(json!(99), &first), true).is_err());
        assert_eq!(kept_with(&config, ask(json!(0), &first), true).unwrap().presets, config.presets[1..]);
        assert_eq!(
            kept_with(&config, ask(Value::Null, &Value::Null), false).unwrap().presets.last().unwrap().name,
            "Short"
        );
        assert!(kept_with(&config, ask(Value::Null, &Value::Null), true).is_err());
        assert!(kept_with(&config, json!({ "kind": "seat", "item": item }), false).is_err());
        assert!(kept_with(&config, json!({ "kind": "snippet", "item": { "name": " ", "text": "x" } }), false).is_err());
    }

    #[test]
    fn the_apps_settings_need_leave() {
        for what in APP_COMMANDS {
            assert!(needs_leave(what, &Value::Null), "{what}");
        }
        assert!(needs_leave("models", &json!({ "agent": true })) && needs_leave("models", &Value::Null));
        assert!(!needs_leave("models", &json!({ "agent": false })));
        assert!(!needs_leave("edit_seat", &Value::Null) && !needs_leave("talk_settings", &Value::Null));
    }
}
