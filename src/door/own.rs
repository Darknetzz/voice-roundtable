//! The engine on the phone itself: the same door and the same messages, with no connection between.

use super::{Changed, Door, Phones, locked, run};
use crate::backup::{self, Held, Parts};
use crate::config::Config;
use crate::engine::{Engine, Wake};
use crate::history::Format;
use crate::line::{self, Asked, Carrier, Host, Link, Message, Phone, answer, sound_in, sound_out, take};
use crate::place::Out;
use anyhow::Result;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;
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
        let screen = phones.clone();
        let door = Arc::new(Door {
            engine: Arc::new(Mutex::new(engine)),
            windows: Arc::new(Mutex::new(HashMap::new())),
            wake,
            phones,
            told: Box::new(move |changed| {
                let Changed::News(news) = changed else { return };
                let Some(link) = locked(&screen.links).get(&ID).cloned() else { return };
                for new in news {
                    link.send(&json!({ "news": { "id": new.id, "title": new.title, "told": new.what.told() } }));
                }
            }),
        });
        let kept = Arc::downgrade(&door);
        std::thread::spawn(move || run(kept, woken));
        Own { door, sessions: AtomicU64::new(0) }
    }

    /// Whether anything goes on in it, such as a reply: worth keeping the app alive for.
    pub fn busy(&self) -> bool {
        locked(&self.door.engine).busy()
    }

    /// What backs it up and restores it, to be used without holding on to this.
    pub fn copies(&self) -> Copies {
        Copies(self.door.clone())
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

/// Backups of what is on the phone. The app asks for these past the door: no phone that connects can.
pub struct Copies(Arc<Door>);

impl Copies {
    /// Keys are left out: here a key goes by its name in every file (`config::hand`).
    const PARTS: Parts = Parts {
        conversations: true,
        presets: true,
        snippets: true,
        agents: true,
        servers: true,
        settings: false,
        connectors: false,
        scenarios: false,
        memories: false,
        keys: false,
    };

    /// Write everything into a zip file.
    pub fn backup(&self, to: &Path) -> Result<()> {
        let (config, folder, me) = {
            let engine = locked(&self.0.engine);
            (engine.config.clone(), engine.folder(), engine.here.turns.me().to_owned())
        };
        backup::write(&config, &folder, to, Self::PARTS, Format::Json, &me).map(drop)
    }

    /// Add what a backup has that is not here, from this app or a computer's. Says in a line what came.
    pub fn restore(&self, from: &Path) -> Result<String> {
        if backup::peek(&[from.to_path_buf()]) == Held::default() {
            anyhow::bail!("That is not a backup of Roundtable.");
        }
        let (config, folder) = {
            let engine = locked(&self.0.engine);
            (engine.config.clone(), engine.folder())
        };
        let taken = backup::take_own(&config, &folder, from, Self::PARTS);
        // What was taken before a part failed is there all the same.
        let (changed, line) = match taken {
            Ok(mut taken) => (taken.config.take(), Ok(taken.line())),
            Err(e) => (None, Err(e)),
        };
        locked(&self.0.engine).restored(changed);
        let _ = self.0.wake.send(());
        line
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
    use serde_json::Value;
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
        let mut config = Config::load_own(dir.to_path_buf()).unwrap();
        // Seats keep their agent's name, to be found by it.
        config.auto = config::Auto::default();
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
        let edition = screen.state["edition"].as_u64().unwrap();
        // The first line says that it joined.
        let react = |edition| json!({ "index": 1, "edition": edition, "emoji": "🎉" });
        assert!(screen.ask("react", react(edition + 1)).is_err(), "the lines are others by now");
        screen.ask("react", react(edition)).unwrap();
        screen.until(|seen| seen.all.contains(r#""reactions":[["🎉",["You"],true]]"#));
        assert!(screen.ask("pin", json!({ "id": 1, "pinned": true })).is_err(), "no such conversation");
        screen.ask("pin", json!({ "id": id, "pinned": true })).unwrap();
        screen.until(|seen| seen.state["history"][0]["pinned"] == true);
        drop((screen, own));

        // Again, as after the app was closed.
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        screen.until(|seen| seen.state.get("history").is_some_and(|kept| kept[0]["id"] == id));
        screen.ask("open", json!({ "id": id })).unwrap();
        screen.until(|seen| seen.state.get("lines").is_some_and(|lines| lines.to_string().contains("Hello there")));
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"][0]["name"], "Local");

        let export = |format: &str| json!({ "id": id, "format": format });
        let read = screen.ask("export", export("markdown")).unwrap();
        assert!(
            read["name"].as_str().unwrap().ends_with(".md") && read["text"].as_str().unwrap().contains("Hello there")
        );
        let whole = screen.ask("export", export("json")).unwrap();
        assert!(whole["name"].as_str().unwrap().ends_with(".json"));
        assert_eq!(serde_json::from_str::<Value>(whole["text"].as_str().unwrap()).unwrap()["id"], id);
        assert!(screen.ask("export", export("html")).is_err());
        assert!(screen.ask("export", json!({ "id": 1, "format": "json" })).is_err(), "no such conversation");

        screen.ask("delete_server", json!({ "table": "local" })).unwrap();
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"], json!([]));
        screen.ask("delete", json!({ "id": id })).unwrap();
        screen.until(|seen| seen.state.get("history") == Some(&json!([])));
        drop((screen, own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seats_are_added_until_the_conversation_is_full() {
        let dir = folder("seats");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        screen.ask("save_server", server("local", "")).unwrap();
        let name = screen.ask("add_agent", json!({ "server": "local" })).unwrap();
        screen.ask("new", json!({})).unwrap();
        assert!(screen.ask("add_seat", json!({ "name": "Nobody" })).is_err());
        for _ in 0..crate::config::Config::default().max_seats {
            screen.ask("add_seat", json!({ "name": name })).unwrap();
        }
        assert!(screen.ask("add_seat", json!({ "name": name })).is_err());
        screen.until(|seen| seen.state.get("full") == Some(&json!(true)));
        assert_eq!(screen.state["absent"], json!([]), "one refused is not one who left");

        // One who left comes back as it was, though no agent has its name.
        screen.ask("say", json!({ "to": [], "text": "Hello there", "answer": false })).unwrap();
        screen.ask("take_out", json!({ "name": "Local 2" })).unwrap();
        screen.until(|seen| seen.state["absent"][0][0] == "Local 2");
        screen.ask("add_seat", json!({ "name": "Local 2" })).unwrap();
        screen.until(|seen| seen.state["absent"] == json!([]) && seen.state["full"] == true);
        drop((screen, own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_agent_whose_server_names_no_model_is_said_to_have_none() {
        let dir = folder("default");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        let mut bare = server("bare", "");
        bare["server"]["model"] = json!("");
        for server in [server("local", ""), bare] {
            screen.ask("save_server", server).unwrap();
        }
        for table in ["local", "bare"] {
            screen.ask("add_agent", json!({ "server": table })).unwrap();
        }
        let agents = screen.ask("settings", json!({})).unwrap()["agents"].clone();
        assert_eq!((&agents[0]["has_default"], &agents[1]["has_default"]), (&json!(true), &json!(false)));
        drop((screen, own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_in_the_conversation_is_given_and_no_other() {
        let dir = folder("file");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        screen.ask("save_server", server("local", "")).unwrap();
        let name = screen.ask("add_agent", json!({ "server": "local" })).unwrap();
        screen.ask("edit_agent", json!({ "name": name, "changes": { "files": true } })).unwrap();
        screen.ask("new", json!({})).unwrap();
        screen.ask("add_seat", json!({ "name": name })).unwrap();
        let seats = screen.ask("talk_settings", json!({})).unwrap()["seats"].clone();
        assert_eq!(seats[0]["files"], true, "a seat has it from its agent");
        own.door.file(&phone(), "plan.md", b"# Plan".to_vec()).unwrap();
        screen.ask("say", json!({ "to": [], "text": "Here", "answer": false })).unwrap();
        let given = |name: &str| own.door.asked(&phone(), "file", json!({ "name": name }));
        assert!(matches!(given("plan.md"), Ok(Answer::Bytes(bytes)) if bytes == b"# Plan"));
        for other in ["none.md", "../../providers.toml", "providers.toml"] {
            assert!(given(other).is_err(), "{other}");
        }
        drop((screen, own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_screen_is_told_who_replied_but_not_what() {
        let dir = folder("news");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        screen.ask("save_server", server("local", "")).unwrap();
        let name = screen.ask("add_agent", json!({ "server": "local" })).unwrap();
        screen.ask("new", json!({})).unwrap();
        screen.ask("add_seat", json!({ "name": name })).unwrap();
        let say = |text: &str| json!({ "to": [], "text": text, "answer": true });
        screen.ask("say", say("Hello there")).unwrap();
        let news = loop {
            let next = screen.next();
            if next.get("news").is_some() {
                break next["news"].clone();
            }
        };
        assert_eq!(news["told"], "Local replied");
        assert!(news["id"].is_u64() && news["title"].is_string(), "{news}");
        assert_eq!(news.as_object().unwrap().len(), 3, "nothing of what was said: {news}");

        locked(&own.door.engine).mute(news["id"].as_u64().unwrap(), true);
        screen.all.clear();
        screen.ask("say", say("And again")).unwrap();
        screen.until(|seen| seen.all.contains("\"kind\":\"model\"") && seen.state.get("busy") == Some(&json!(false)));
        // Answered in a later round, by when it would have come.
        std::thread::sleep(Duration::from_millis(200));
        screen.ask("settings", json!({})).unwrap();
        assert!(!screen.all.contains("\"news\""), "a muted one is not told of");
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
    fn a_backup_brings_everything_back_but_the_keys() {
        let (dir, other) = (folder("backup"), folder("restored"));
        let zip = dir.join("backup.zip");
        let own = started(&dir);
        let mut screen = Seen::of(&own);
        config::hand("OWN_BACKUP_KEY", Some("sk-hidden".into()));
        screen.ask("save_server", server("local", "${OWN_BACKUP_KEY}")).unwrap();
        let name = screen.ask("add_agent", json!({ "server": "local" })).unwrap();
        screen.ask("new", json!({})).unwrap();
        screen.ask("add_seat", json!({ "name": name })).unwrap();
        screen.ask("say", json!({ "to": [], "text": "Hello there", "answer": true })).unwrap();
        screen.until(|seen| seen.all.contains("\"kind\":\"model\"") && seen.state.get("busy") == Some(&json!(false)));
        own.copies().backup(&zip).unwrap();
        let again = own.copies().restore(&zip).unwrap();
        assert!(again.starts_with("Nothing new imported."), "{again}");
        drop((screen, own));
        config::hand("OWN_BACKUP_KEY", None);

        let own = started(&other);
        let mut screen = Seen::of(&own);
        // The presets it began with are there already.
        let line = own.copies().restore(&zip).unwrap();
        assert!(line.starts_with("Imported 1 conversation, 1 agent, 1 server."), "{line}");
        screen.until(|seen| seen.state.get("history").is_some_and(|kept| kept[0]["id"].is_u64()));
        let id = screen.state["history"][0]["id"].clone();
        screen.ask("open", json!({ "id": id })).unwrap();
        screen.until(|seen| seen.state.get("lines").is_some_and(|lines| lines.to_string().contains("Hello there")));
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"][0]["name"], "Local");
        assert_eq!(screen.ask("servers", json!({})).unwrap()[0]["key_unset"], true);
        std::fs::write(&zip, "no zip").unwrap();
        assert!(own.copies().restore(&zip).is_err());
        drop((screen, own));
        for dir in [dir, other] {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_computers_backup_brings_no_key_and_no_cli() {
        let (dir, pc) = (folder("from-pc"), folder("pc"));
        std::fs::write(pc.join("providers.toml"), "[box]\nurl = \"http://a.example/v1\"\nkey = \"sk-plain\"\n")
            .unwrap();
        let seat =
            config::Seat { name: "Box".into(), provider: "box".into(), ..config::Seat::of(config::Agent::Custom) };
        let mut config = Config { base: pc.clone(), ..Config::default() };
        config.seats.push(seat);
        let zip = pc.join("backup.zip");
        let parts = Parts { agents: true, servers: true, keys: true, ..Parts::default() };
        backup::write(&config, &pc.join("conversations"), &zip, parts, Format::Json, "Ada").unwrap();
        let own = started(&dir);
        assert_eq!(own.copies().restore(&zip).unwrap(), "Imported 1 agent, 1 server.");
        let written = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
        assert!(written.contains("[box]") && !written.contains("sk-plain"), "{written}");
        let mut screen = Seen::of(&own);
        assert_eq!(screen.ask("settings", json!({})).unwrap()["agents"].as_array().unwrap().len(), 1);
        assert_eq!(screen.ask("servers", json!({})).unwrap()[0]["has_key"], false);
        drop((screen, own));
        for dir in [dir, pc] {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_computers_servers_and_agents_are_taken_over_without_keys() {
        let (dir, pc) = (folder("takes"), folder("hands"));
        std::fs::write(
            pc.join("providers.toml"),
            "[box]\nurl = \"http://ann:pass@localhost:1234/v1\"\nkey = \"sk-plain\"\nheaders = { X-Org = \"org-secret\" }\n\n\
             [gemini]\nurl = \"https://g.example/v1\"\nkey = \"${OWN_PC_KEY}\"\n",
        )
        .unwrap();
        let mut config = Config { base: pc.clone(), ..Config::default() };
        let clis = config.seats.len();
        config.seats.push(config::Seat {
            name: "Box".into(),
            provider: "box".into(),
            instructions: "Be brief.".into(),
            ..config::Seat::of(config::Agent::Custom)
        });
        config.seats.push(config::Seat { name: "Llama".into(), ..config::Seat::of(config::Agent::Ollama) });
        let computer = Own::with(|wake| stubbed(config, wake));
        let allowed = Phone { owner: false, ..phone() };
        let refused = computer.door.asked(&Phone { settings: false, ..allowed.clone() }, "setup", Value::Null).err();
        assert!(refused.unwrap().contains("may not change settings"));
        let Ok(Answer::Value(setup)) = computer.door.asked(&allowed, "setup", Value::Null) else { panic!() };
        let sent = setup.to_string();
        assert!(
            !["sk-plain", "org-secret", "OWN_PC_KEY", "ann", "pass"].iter().any(|secret| sent.contains(secret)),
            "{sent}"
        );

        let own = started(&dir);
        let mut screen = Seen::of(&own);
        let args = json!({ "setup": setup, "host": "192.168.1.5" });
        let line = screen.ask("take_setup", args.clone()).unwrap()["line"].clone();
        assert_eq!(
            line,
            format!(
                "Imported 2 agents, 3 servers. Some keys are missing: type them under Servers. \
                 {clis} agents run a program on the computer and stay there."
            )
        );
        let servers = screen.ask("servers", json!({})).unwrap();
        let of = |table: &str| servers.as_array().unwrap().iter().find(|server| server["table"] == table).unwrap();
        assert_eq!((&of("box")["url"], &of("box")["key_unset"]), (&json!("http://192.168.1.5:1234/v1"), &json!(true)));
        assert_eq!((&of("gemini")["url"], &of("gemini")["key_unset"]), (&json!("https://g.example/v1"), &json!(true)));
        assert_eq!(
            (&of("ollama")["url"], &of("ollama")["key_unset"]),
            (&json!("http://192.168.1.5:11434/v1"), &json!(false))
        );
        let agents = screen.ask("settings", json!({})).unwrap()["agents"].clone();
        assert_eq!((&agents[0]["name"], &agents[0]["instructions"]), (&json!("Box"), &json!("Be brief.")));
        assert_eq!((&agents[1]["name"], agents.as_array().unwrap().len()), (&json!("Llama"), 2));

        // Again: what is here stays as it is.
        let again = screen.ask("take_setup", args).unwrap()["line"].clone();
        assert!(again.as_str().unwrap().starts_with("Nothing new imported. 5 were already here."), "{again}");
        for host in ["", "a/b", "me@there"] {
            assert!(screen.ask("take_setup", json!({ "setup": {}, "host": host })).is_err(), "{host}");
        }
        // A computer with nothing to give.
        let nothing = json!({ "setup": { "servers": "", "agents": "", "left": 1 }, "host": "[fd00::1]" });
        assert_eq!(
            screen.ask("take_setup", nothing).unwrap()["line"],
            "Nothing new imported. Some keys are missing: type them under Servers. 1 agent runs a program on the computer and stays there."
        );
        drop((screen, own, computer));
        for dir in [dir, pc] {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn keys_are_handed_over_once_the_user_says_so() {
        let (dir, pc) = (folder("keyed"), folder("keys-pc"));
        let table = "[box]\nurl = \"http://a.example/v1\"\nheaders = { apikey = \"sk-handed\" }\n";
        std::fs::write(pc.join("providers.toml"), table).unwrap();
        let computer = Own::with(|wake| stubbed(Config { base: pc.clone(), ..Config::default() }, wake));
        let guest = Phone { id: 7, owner: false, ..phone() };
        let ask = |phone: &Phone| computer.door.asked(phone, "setup_keys", Value::Null);
        assert_eq!(ask(&guest).err().unwrap(), "not connected");
        assert!(ask(&phone()).err().unwrap().contains("cannot do that"), "never to the screen of a phone's own engine");
        computer.door.came(&guest, Link::new(1, Screen(|_| {})));
        assert!(ask(&Phone { settings: false, ..guest.clone() }).err().unwrap().contains("may not change settings"));

        // `Some` answers the question, None has the phone go.
        let asked = |answer: Option<bool>| {
            std::thread::scope(|scope| {
                let waits = scope.spawn(|| ask(&guest));
                let end = Instant::now() + Duration::from_secs(10);
                let (number, name) = loop {
                    if let Some(asked) = computer.door.phones.keys_asked() {
                        break asked;
                    }
                    assert!(Instant::now() < end);
                    std::thread::sleep(Duration::from_millis(5));
                };
                assert_eq!(name, guest.name);
                assert!(ask(&guest).err().unwrap().contains("already"));
                computer.door.phones.allow_keys(number + 1, true);
                assert!(computer.door.phones.keys_asked().is_some(), "an answer to another question");
                match answer {
                    Some(yes) => computer.door.phones.allow_keys(number, yes),
                    None => computer.door.gone(guest.id, 1),
                }
                let answer = waits.join().unwrap();
                assert!(computer.door.phones.keys_asked().is_none());
                answer
            })
        };
        assert_eq!(asked(Some(false)).err().unwrap(), "it was not allowed on the computer");
        let Ok(Answer::Value(mut setup)) = asked(Some(true)) else { panic!() };
        assert!(asked(None).is_err());
        let secrets = setup.as_object_mut().unwrap().remove("secrets").unwrap();
        let (name, secret) = secrets.as_object().unwrap().iter().next().unwrap();
        assert_eq!(secret, "sk-handed");
        assert!(!setup.to_string().contains("sk-handed"));

        // The phone has the server already, from an import without the keys.
        let own = started(&dir);
        std::fs::write(dir.join("providers.toml"), table.replace("sk-handed", "")).unwrap();
        let mut screen = Seen::of(&own);
        let args = |setup: &Value| json!({ "setup": setup, "host": "10.0.0.2" });
        let mut open = setup.clone();
        open["secrets"] = secrets.clone();
        assert!(screen.ask("take_setup", args(&open)).is_err(), "a key in a message");
        config::hand(name, Some("sk-handed".into()));
        let taken = screen.ask("take_setup", args(&setup)).unwrap();
        assert!(taken["line"].as_str().unwrap().contains("1 server got its missing keys."), "{taken}");
        assert_eq!(taken["keys"], json!([name]));
        let header = screen.ask("servers", json!({})).unwrap()[0]["headers"][0].clone();
        assert_eq!((&header["set"], &header["unset"], &header["from"]), (&json!(true), &json!(false), &json!(name)));
        assert!(!screen.all.contains("sk-handed"));
        assert!(!std::fs::read_to_string(dir.join("providers.toml")).unwrap().contains("sk-handed"));
        config::hand(name, None);
        drop((screen, own, computer));
        for dir in [dir, pc] {
            let _ = std::fs::remove_dir_all(&dir);
        }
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
    fn added_seats_have_names_and_colours_at_random_until_that_is_turned_off() {
        let dir = folder("auto");
        let config = Config::load_own(dir.clone()).unwrap();
        let own = Own::with(|wake| stubbed(config, wake));
        let mut screen = Seen::of(&own);
        screen.ask("save_server", server("local", "")).unwrap();
        let name = screen.ask("add_agent", json!({ "server": "local" })).unwrap();
        screen.ask("new", json!({})).unwrap();
        for _ in 0..2 {
            screen.ask("add_seat", json!({ "name": name })).unwrap();
        }
        let talk = screen.ask("talk_settings", json!({})).unwrap();
        let (one, other) = (&talk["seats"][0], &talk["seats"][1]);
        assert!(one["name"] != other["name"] && one["colour"] != other["colour"], "{one} {other}");
        for seat in [one, other] {
            let known = talk["names"].as_array().unwrap().iter().any(|l| l.as_array().unwrap().contains(&seat["name"]));
            assert!(known, "{seat}");
        }
        let off = json!({ "changes": { "auto": { "when": "never", "name": "voice", "colour": false } } });
        screen.ask("set_settings", off).unwrap();
        drop((screen, own));
        assert_eq!(Config::load_own(dir.clone()).unwrap().auto, config::Auto::default(), "off stays off");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_from_before_are_given_random_names_once() {
        use config::Auto;
        let dir = folder("auto-before");
        let kept = |auto: Auto| {
            let _ = std::fs::remove_file(dir.join("auto-begun"));
            Config { base: dir.clone(), auto, ..Config::default() }.save().unwrap();
            Config::load_own(dir.clone()).unwrap().auto
        };
        let chosen = Auto { colour: true, ..Auto::default() };
        assert_eq!(kept(chosen.clone()), chosen, "what was chosen stays");
        assert_eq!(kept(Auto::default()), Auto::own());
        assert_eq!(Config::load_own(dir.clone()).unwrap().auto, Auto::own(), "it is saved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phone_answers_in_your_language_until_another_is_set() {
        let dir = folder("language");
        let load = || Config::load_own(dir.clone()).unwrap();
        assert_eq!(load().reply_language, "", "a new phone");
        Config { reply_language: "English".into(), ..load() }.save().unwrap();
        assert_eq!(load().reply_language, "English", "chosen, it stays");
        std::fs::remove_file(dir.join("language-begun")).unwrap();
        assert_eq!(load().reply_language, "", "settings from before");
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
