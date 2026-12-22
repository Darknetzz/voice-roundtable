//! What a phone and the app say to each other, whatever carries it: a connection (`remote.rs`), or
//! nothing at all where the engine is on the phone itself (`door/own.rs`). `docs/phone.md`
//! describes the messages.

use crate::place::Out;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Raised when an app and a phone of different versions would not understand each other.
pub const PROTOCOL: u32 = 1;

/// What the first byte of a binary message says it holds: sound from the phone's microphone and to
/// its speaker, a file and bytes that were asked for, and how much of the sound was played.
const HEARD: u8 = 1;
const SPOKEN: u8 = 2;
const FILE_SENT: u8 = 3;
const BYTES_ASKED: u8 = 4;
const PLAYED: u8 = 5;

/// What the app does for the phones. Called from the server's threads, never with its lock held.
pub trait Host: Send + Sync {
    /// A phone is connected, and is written to through `link`.
    fn came(&self, phone: &Phone, link: Link);
    /// That connection ended. The phone may have a newer one: `session` tells them apart.
    fn gone(&self, phone: u64, session: u64);
    /// A phone asks for something by name.
    fn asked(&self, phone: &Phone, what: &str, args: Value) -> Result<Answer, String>;
    /// Whether carrying this out may take seconds. It is then done beside what is asked next, which
    /// may be the sound of a call.
    fn slow(&self, _what: &str) -> bool {
        false
    }
    /// A phone sent a file for the message being written.
    fn file(&self, phone: &Phone, name: &str, bytes: Vec<u8>) -> Result<(), String>;
    /// Something about a call on this phone. On the thread that reads: it must not wait.
    fn sound(&self, phone: u64, sound: Sound);
    /// What the settings page shows (`Remote::shown`) changed.
    fn changed(&self);
}

/// What a phone sends while in a call.
pub enum Sound<'a> {
    /// Its microphone's 16-bit samples (`Far::heard`).
    Heard(&'a [u8]),
    /// How many samples it has played of a run (`Far::played`).
    Played(u32, u32),
}

pub fn sound_in(bytes: &[u8]) -> Option<Sound<'_>> {
    match bytes.split_first()? {
        (&HEARD, pcm) => Some(Sound::Heard(pcm)),
        (&PLAYED, rest) => {
            let (run, samples) = rest.split_first_chunk::<4>()?;
            Some(Sound::Played(u32::from_be_bytes(*run), u32::from_be_bytes(samples.try_into().ok()?)))
        }
        _ => None,
    }
}

pub enum Answer {
    Value(Value),
    Bytes(Vec<u8>),
}

/// A paired phone.
#[derive(Clone, Debug, PartialEq)]
pub struct Phone {
    pub id: u64,
    pub name: String,
    /// It may start work handed to a code agent.
    pub tasks: bool,
    /// It may change the app's settings.
    pub settings: bool,
    /// The engine is on this very phone, whose user it belongs to: they may do what is done at the computer
    /// else, such as set up servers. Never so for one that connects.
    pub owner: bool,
}

/// What takes messages to one phone: a connection, or the app itself where the engine is on the phone.
pub trait Carrier: Send + Sync {
    fn put(&self, message: Message);
    fn sound(&self, sound: Out);
    fn close(&self);
}

/// A message, as either end sends it.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Text(String),
    Bytes(Vec<u8>),
}

/// The way to one connected phone.
#[derive(Clone)]
pub struct Link {
    pub session: u64,
    carrier: Arc<dyn Carrier>,
}

impl Link {
    pub fn new(session: u64, carrier: impl Carrier + 'static) -> Link {
        Link { session, carrier: Arc::new(carrier) }
    }

    pub fn send(&self, message: &Value) {
        self.carrier.put(Message::Text(message.to_string()));
    }

    /// The way of a call's sound to this phone.
    pub fn way(&self) -> crate::place::Way {
        let link = self.clone();
        Box::new(move |out| match out {
            Out::Hush(run) => link.send(&json!({ "hush": run })),
            sound => link.carrier.sound(sound),
        })
    }

    pub fn close(&self) {
        self.carrier.close();
    }
}

/// A piece of sound as a message, unless it is not to be played any more.
pub fn sound_out(sound: Out) -> Option<Vec<u8>> {
    match sound {
        Out::Sound { run, now, pcm } if now.load(Ordering::Relaxed) == run => {
            Some([&[SPOKEN][..], &run.to_be_bytes(), &pcm].concat())
        }
        _ => None,
    }
}

/// The first message to a phone: who it talks to, and what it may do there.
pub fn welcome(pc: &str, phone: &Phone) -> Value {
    let version = env!("CARGO_PKG_VERSION");
    let Phone { tasks, settings, owner, .. } = phone;
    // The engine on the phone, and a server built without voice, have no voices or ears.
    let calls = !owner && cfg!(feature = "voice");
    json!({ "welcome": {
        "pc": pc, "tasks": tasks, "settings": settings, "version": version, "calls": calls, "owner": owner,
    } })
}

/// `{"id": 1, "do": "say", "args": {...}}`: answered with the same id.
#[derive(Deserialize)]
pub struct Asked {
    pub id: u32,
    #[serde(rename = "do")]
    pub what: String,
    #[serde(default)]
    pub args: Value,
}

/// Carry out a request and answer it.
pub fn answer(host: &dyn Host, phone: &Phone, link: &Link, Asked { id, what, args }: Asked) {
    match host.asked(phone, &what, args) {
        Ok(Answer::Value(value)) => link.send(&json!({ "id": id, "ok": value })),
        Ok(Answer::Bytes(bytes)) => {
            let head = [&[BYTES_ASKED][..], &id.to_be_bytes()].concat();
            link.carrier.put(Message::Bytes([head, bytes].concat()));
        }
        Err(why) => link.send(&json!({ "id": id, "error": why })),
    }
}

/// Take in a file, and say whether it is attached.
pub fn take(host: &dyn Host, phone: &Phone, link: &Link, bytes: &[u8]) {
    let Some((id, name, file)) = file_in(bytes) else { return };
    match host.file(phone, name, file.to_vec()) {
        Ok(()) => link.send(&json!({ "id": id, "ok": null })),
        Err(why) => link.send(&json!({ "id": id, "error": why })),
    }
}

/// A file as a phone sends it: `FILE_SENT`, the request's id, the length of its name, the name
/// and the bytes.
fn file_in(bytes: &[u8]) -> Option<(u32, &str, &[u8])> {
    let rest = bytes.strip_prefix(&[FILE_SENT])?;
    let (id, rest) = rest.split_first_chunk::<4>()?;
    let (length, rest) = rest.split_first_chunk::<2>()?;
    let (name, file) = rest.split_at_checked(u16::from_be_bytes(*length) as usize)?;
    Some((u32::from_be_bytes(*id), std::str::from_utf8(name).ok()?, file))
}

/// What changed from `was` to `now`, two objects, for a phone that has the first: the fields that
/// are new or other, null for those that went, and of `lines` those from the first that differs.
/// None when nothing did.
pub fn changes(was: &Value, now: &Value) -> Option<Value> {
    let nothing = serde_json::Map::new();
    let (was, now) = (was.as_object().unwrap_or(&nothing), now.as_object().unwrap_or(&nothing));
    let mut out = serde_json::Map::new();
    for (key, value) in now {
        let old = was.get(key);
        if old == Some(value) {
            continue;
        }
        let changed = match value.as_array().filter(|_| key == "lines") {
            Some(new) => {
                let old = old.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
                let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
                json!({ "from": same, "lines": new[same..] })
            }
            None => value.clone(),
        };
        out.insert(key.clone(), changed);
    }
    for key in was.keys().filter(|key| !now.contains_key(*key)) {
        out.insert(key.clone(), Value::Null);
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_as_it_was_sent() {
        let sent = [&[FILE_SENT, 0, 0, 1, 2, 0, 5][..], b"a.txt", b"hello"].concat();
        assert_eq!(file_in(&sent), Some((258, "a.txt", &b"hello"[..])));
        assert_eq!(file_in(&sent[..9]), None);
        assert_eq!(file_in(&[1, 2]), None);
    }

    /// As the phone does it.
    fn applied(mut has: Value, changed: Value) -> Value {
        for (key, value) in changed.as_object().unwrap() {
            if key == "lines" && !value.is_null() {
                let mut lines = has["lines"].as_array().cloned().unwrap_or_default();
                lines.truncate(value["from"].as_u64().unwrap() as usize);
                lines.extend(value["lines"].as_array().unwrap().iter().cloned());
                has["lines"] = lines.into();
            } else if value.is_null() {
                has.as_object_mut().unwrap().remove(key);
            } else {
                has[key] = value.clone();
            }
        }
        has
    }

    #[test]
    fn changes_make_the_old_state_the_new_one() {
        let states = [
            json!({}),
            json!({ "history": [1, 2] }),
            json!({ "history": [1, 2], "key": 3, "lines": ["a", "b", "c"] }),
            json!({ "history": [1, 2], "key": 3, "lines": ["a", "b", "c", "d"] }),
            json!({ "history": [2], "key": 3, "lines": ["a", "x"] }),
            json!({ "history": [2], "key": 3, "lines": [] }),
        ];
        for was in &states {
            for now in &states {
                match changes(was, now) {
                    Some(changed) => assert_eq!(applied(was.clone(), changed), *now),
                    None => assert_eq!(was, now),
                }
            }
        }
        assert_eq!(changes(&states[2], &states[3]), Some(json!({ "lines": { "from": 3, "lines": ["d"] } })));
    }

    #[test]
    fn sound_is_told_from_other_messages() {
        assert!(matches!(sound_in(&[1, 7, 8]), Some(Sound::Heard([7, 8]))));
        assert!(matches!(sound_in(&[5, 0, 0, 0, 2, 0, 0, 1, 0]), Some(Sound::Played(2, 256))));
        assert!(sound_in(&[5, 0, 0]).is_none() && sound_in(&[3, 0]).is_none() && sound_in(&[]).is_none());
    }
}
