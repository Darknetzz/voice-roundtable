//! The engine on the phone itself: the same door and the same messages, with no connection between.

use super::{Door, Phones, locked, run};
use crate::config::Config;
use crate::engine::{Engine, Wake};
use crate::line::{self, Asked, Carrier, Host, Link, Message, Phone, answer, sound_in, sound_out, take};
use crate::place::Out;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

/// Its only phone.
const ID: u64 = 1;

fn phone() -> Phone {
    Phone { id: ID, name: "This phone".into(), tasks: false, settings: true, owner: true }
}

/// The engine and what keeps it going. Dropped, it ends.
pub struct Own {
    door: Arc<Door>,
    sessions: AtomicU64,
}

impl Own {
    /// `config` is from `Config::load_own`.
    pub fn start(config: Config) -> Own {
        Own::with(|wake| Engine::new(config, wake))
    }

    fn with(make: impl FnOnce(Wake) -> Engine) -> Own {
        let (wake, woken) = mpsc::channel();
        let notify = wake.clone();
        let engine = make(Arc::new(move || {
            let _ = notify.send(());
        }));
        let phones = Arc::new(Phones::new(engine.site()));
        let door = Arc::new(Door {
            engine: Arc::new(Mutex::new(engine)),
            windows: Arc::new(Mutex::new(HashMap::new())),
            wake,
            phones,
            told: Box::new(|_| {}),
        });
        let kept = Arc::downgrade(&door);
        std::thread::spawn(move || run(kept, woken));
        Own { door, sessions: AtomicU64::new(0) }
    }

    /// Whether anything goes on in it, such as a reply: worth keeping the app alive for.
    pub fn busy(&self) -> bool {
        locked(&self.door.engine).busy()
    }

    /// Begin a session with the screen, which is sent its messages through `out`, from several threads.
    pub fn connect(&self, out: impl Fn(Message) + Send + Sync + 'static) -> Session {
        let session = self.sessions.fetch_add(1, Ordering::Relaxed) + 1;
        let link = Link::new(session, Screen(out));
        link.send(&line::welcome("This phone", &phone()));
        self.door.came(&phone(), link.clone());
        let (door, worker) = (self.door.clone(), link.clone());
        let (jobs, asked) = mpsc::channel::<Message>();
        std::thread::spawn(move || {
            // What asks a server goes on beside the rest, one after another.
            let (slow, waiting) = mpsc::channel::<Asked>();
            let (beside, link) = (door.clone(), worker.clone());
            std::thread::spawn(move || waiting.iter().for_each(|asked| answer(&*beside, &phone(), &link, asked)));
            for message in asked {
                match message {
                    Message::Text(text) => match serde_json::from_str::<Asked>(&text) {
                        Ok(asked) if door.slow(&asked.what) => drop(slow.send(asked)),
                        Ok(asked) => answer(&*door, &phone(), &worker, asked),
                        Err(_) => {}
                    },
                    Message::Bytes(bytes) => match sound_in(&bytes) {
                        Some(sound) => door.sound(ID, sound),
                        None => take(&*door, &phone(), &worker, &bytes),
                    },
                }
            }
        });
        Session { door: self.door.clone(), session, jobs }
    }
}

/// The way to the screen.
struct Screen<F>(F);

impl<F: Fn(Message) + Send + Sync> Carrier for Screen<F> {
    fn put(&self, message: Message) {
        self.0(message);
    }

    fn sound(&self, sound: Out) {
        if let Some(bytes) = sound_out(sound) {
            self.0(Message::Bytes(bytes));
        }
    }

    fn close(&self) {}
}

/// The screen's end. Dropped, the screen is gone; what goes on in the conversations goes on.
pub struct Session {
    door: Arc<Door>,
    session: u64,
    jobs: Sender<Message>,
}

impl Session {
    /// Take a message from the screen. It is answered later.
    pub fn take(&self, message: Message) {
        let _ = self.jobs.send(message);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.door.gone(ID, self.session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::engine::tests::stubbed;
    use crate::line::Answer;
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("roundtable-own-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The screen: what it was told so far, and the way to ask.
    struct Seen {
        session: Session,
        heard: Receiver<Message>,
        state: serde_json::Map<String, Value>,
        all: String,
        asked: u32,
    }

    impl Seen {
        fn of(own: &Own) -> Seen {
            let (send, heard) = mpsc::channel();
            let session = own.connect(move |message| drop(send.send(message)));
            Seen { session, heard, state: Default::default(), all: String::new(), asked: 0 }
        }

        fn next(&mut self) -> Value {
            let Message::Text(text) = self.heard.recv_timeout(Duration::from_secs(10)).unwrap() else {
                return Value::Null;
            };
            self.all += &text;
            let message: Value = serde_json::from_str(&text).unwrap();
            for (key, value) in message["state"].as_object().into_iter().flatten() {
                self.state.insert(key.clone(), value.clone());
            }
            message
        }

        fn ask(&mut self, what: &str, args: Value) -> Result<Value, String> {
            self.asked += 1;
            self.session.take(Message::Text(json!({ "id": self.asked, "do": what, "args": args }).to_string()));
            loop {
                let next = self.next();
                if next["id"] == self.asked {
                    return next["error"].as_str().map_or(Ok(next["ok"].clone()), |why| Err(why.into()));
                }
            }
        }

        fn until(&mut self, done: impl Fn(&Seen) -> bool) {
            let end = Instant::now() + Duration::from_secs(10);
            while !done(self) {
                assert!(Instant::now() < end, "it did not come: {:?}", self.state);
                self.next();
            }
        }
    }

    fn started(dir: &Path) -> Own {
        let config = Config::load_own(dir.to_path_buf()).unwrap();
        Own::with(|wake| stubbed(config, wake))
    }

    fn server(table: &str, key: &str) -> Value {
        json!({ "server": {
            "table": table, "name": "", "url": "http://localhost:1/v1", "model": "small", "tools": "sent", "key": key,
        } })
    }

    #[test]
    fn a_conversation_is_held_and_kept_on_the_phone_alone() {
        let dir = folder("talk");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        let welcome = screen.next()["welcome"].clone();
        assert_eq!((&welcome["owner"], &welcome["calls"]), (&json!(true), &json!(false)));
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"], json!([]), "no CLI is offered");

        screen.ask("save_server", server("local", "${OWN_TEST}")).unwrap();
        let name = screen.ask("add_agent", json!({ "server": "local" })).unwrap();
        assert_eq!(name, "Local");
        screen.ask("new", json!({})).unwrap();
        screen.ask("add_seat", json!({ "name": name })).unwrap();
        screen.ask("say", json!({ "to": [], "text": "Hello there", "answer": true })).unwrap();
        screen.until(|seen| seen.all.contains("\"kind\":\"model\"") && seen.state.get("busy") == Some(&json!(false)));
        let id = screen.state["current"].clone();
        assert!(id.is_u64(), "{id}");
        drop((screen, own));

        // Again, as after the app was closed.
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        screen.until(|seen| seen.state.get("history").is_some_and(|kept| kept[0]["id"] == id));
        screen.ask("open", json!({ "id": id })).unwrap();
        screen.until(|seen| seen.state.get("lines").is_some_and(|lines| lines.to_string().contains("Hello there")));
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"][0]["name"], "Local");

        screen.ask("delete_server", json!({ "table": "local" })).unwrap();
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"], json!([]));
        screen.ask("delete", json!({ "id": id })).unwrap();
        screen.until(|seen| seen.state.get("history") == Some(&json!([])));
        drop((screen, own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_is_kept_by_name_and_never_told() {
        let dir = folder("keys");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        config::hand("OWN_TEST_KEY", Some("sk-very-secret".into()));
        assert!(screen.ask("save_server", server("gemini", "sk-very-secret")).is_err());
        assert!(!dir.join("providers.toml").exists());
        screen.ask("save_server", server("gemini", "${OWN_TEST_KEY}")).unwrap();
        // One called as an agent is.
        assert_eq!(screen.ask("add_agent", json!({ "server": "gemini" })).unwrap(), "Gemini");
        let servers = screen.ask("servers", json!({})).unwrap();
        assert_eq!(servers[0]["key_from"], "OWN_TEST_KEY");
        assert_eq!((&servers[0]["has_key"], &servers[0]["key_unset"]), (&json!(true), &json!(false)));
        // Nothing answers there: the error does not say what was sent.
        assert!(screen.ask("models", json!({ "name": "Gemini", "agent": true })).is_err());
        assert!(!screen.all.contains("very-secret"));
        assert!(!std::fs::read_to_string(dir.join("providers.toml")).unwrap().contains("very-secret"));
        config::hand("OWN_TEST_KEY", None);
        assert_eq!(screen.ask("servers", json!({})).unwrap()[0]["key_unset"], true);
        drop((screen, own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phone_that_connects_may_not_do_what_the_owner_may() {
        let dir = folder("guest");
        let own = started(&dir);
        let guest = Phone { owner: false, tasks: true, ..phone() };
        for what in super::super::OWNERS {
            let args = json!({ "server": "x", "table": "x", "name": "x", "id": 1 });
            let refused = own.door.asked(&guest, what, args).err();
            assert_eq!(refused, Some(format!("a phone cannot do that ({what})")));
        }
        assert!(matches!(own.door.asked(&phone(), "servers", Value::Null), Ok(Answer::Value(_))));
        drop(own);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phones_settings_begin_empty_and_stay_so() {
        let dir = folder("settings");
        for _ in 0..2 {
            let config = Config::load_own(dir.clone()).unwrap();
            assert!(config.seats.is_empty() && crate::plugin::on(&config).is_empty());
            config.save().unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
