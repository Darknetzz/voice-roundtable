//! Voice Roundtable without a window, for phones with the Android app: `roundtable-server <folder>`.
//! What the window's Phone page does is asked for by typing here. Without a terminal, as a service, it
//! only serves the phones it knows.

use anyhow::{Context, Result, ensure};
use roundtable::config::Config;
use roundtable::door::{Changed, Door, Phones, run};
use roundtable::engine::Engine;
use roundtable::news;
use roundtable::plugin;
use roundtable::remote::{Remote, drawn};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

const HELP: &str = "\
pair                     show a code to pair a phone with
yes, no                  let the phone that waits in, or not
keys yes, keys no        let the phone that asks for the servers' keys have them this once, or not
phones                   the phones that are paired
settings <number> on|off whether that phone may change the settings
forget <number>          cut that phone off for good
quit                     stop the server";

/// What the main thread waits for.
enum News {
    /// Phones came, went or wait.
    Phones,
    /// In the conversations.
    Happened(Vec<news::News>),
    Typed(String),
}

fn main() -> Result<()> {
    // Started by a seat's CLI to serve the project tools.
    if roundtable::project::serve_if_asked() {
        return Ok(());
    }
    let folder = std::env::args_os().nth(1).filter(|arg| !arg.to_string_lossy().starts_with('-'));
    let folder = PathBuf::from(folder.context("usage: roundtable-server <folder for its settings and conversations>")?);
    make(&folder).with_context(|| format!("cannot use {}", folder.display()))?;
    // The CLIs run in folders of their own, and are told of files in this one.
    let folder = std::path::absolute(folder)?;
    let config = Config::load_from(folder.clone())?;
    let (phone, voice) = (config.phone.clone(), plugin::is_on(&config, "voice"));

    let (wake, woken) = mpsc::channel();
    let (tell, news) = mpsc::channel();
    let notify = wake.clone();
    let engine = Engine::new(
        config,
        Arc::new(move || {
            let _ = notify.send(());
        }),
    );
    let phones = Arc::new(Phones::new(engine.site()));
    let changed = tell.clone();
    let door = Arc::new(Door {
        engine: Arc::new(Mutex::new(engine)),
        windows: Arc::new(Mutex::new(HashMap::new())),
        wake,
        phones,
        told: Box::new(move |what| {
            let _ = match what {
                Changed::Phones => changed.send(News::Phones),
                Changed::News(news) => changed.send(News::Happened(news)),
                Changed::Settings => Ok(()),
            };
        }),
    });
    let kept = Arc::downgrade(&door);
    std::thread::spawn(move || run(kept, woken));
    let phones = door.phones.clone();
    let remote = Remote::new(&folder, door);
    remote.serve(Some(&phone));
    if let Some(problem) = remote.shown().problem {
        anyhow::bail!("{problem}");
    }
    println!("{}\nPort {}, settings in {}", roundtable::BUILD, phone.port, folder.display());
    println!("{}", if voice { "With calls" } else { "Text only" });
    if remote.shown().phones.is_empty() {
        println!("No phone is paired. Type pair for a code, or help");
    }

    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            let _ = tell.send(News::Typed(line));
        }
    });
    let (mut asked, mut keys) = (None, None);
    for news in news {
        match news {
            News::Phones => {
                let waiting = remote.shown().waiting;
                if waiting != asked {
                    if let Some((name, from)) = &waiting {
                        println!("{:?} at {from} wants in. Type yes or no", name);
                    }
                    asked = waiting;
                }
                let wants = phones.keys_asked();
                if wants != keys {
                    if let Some((_, name)) = &wants {
                        println!("{name:?} asks for the keys of your servers, to keep them. Type keys yes or keys no");
                    }
                    keys = wants;
                }
            }
            News::Happened(news) => remote.tell(news),
            News::Typed(line) if line.trim() == "quit" => break,
            News::Typed(line) => {
                if let Err(e) = carry_out(&remote, &phones, line.trim()) {
                    println!("{e:#}");
                }
            }
        }
    }
    remote.serve(None);
    roundtable::api::unload();
    Ok(())
}

/// The folder, for its owner alone where it is new: conversations, keys and the certificate are in it.
fn make(folder: &std::path::Path) -> std::io::Result<()> {
    let mut making = std::fs::DirBuilder::new();
    making.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut making, 0o700);
    making.create(folder)
}

/// Do what was typed.
fn carry_out(remote: &Remote, phones: &Phones, line: &str) -> Result<()> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words[..] {
        [] => {}
        ["pair"] => {
            remote.pair()?;
            let link = remote.shown().link.context("the code is gone already")?;
            println!("{}\n{link}", drawn(&link).unwrap_or_default());
            println!("Read it with the phone's camera within two minutes. It works once");
        }
        [answer @ ("yes" | "no")] => {
            let (name, _) = remote.shown().waiting.context("no phone waits")?;
            remote.allow(answer == "yes");
            println!("{name:?} was {}", if answer == "yes" { "let in" } else { "turned away" });
        }
        ["keys", answer @ ("yes" | "no")] => {
            let (number, name) = phones.keys_asked().context("no phone asks for the keys")?;
            phones.allow_keys(number, answer == "yes");
            println!("{name:?} {} the keys", if answer == "yes" { "gets" } else { "does not get" });
        }
        ["phones"] => {
            for phone in remote.shown().phones {
                let here = if phone.connected { "connected" } else { "not connected" };
                let may = if phone.settings { ", may change the settings" } else { "" };
                println!("{}  {:?}, {here}{may}", phone.id, phone.name);
            }
        }
        ["settings", id, on @ ("on" | "off")] => remote.let_set(known(remote, id)?, on == "on")?,
        ["forget", id] => remote.forget(known(remote, id)?)?,
        _ => println!("{HELP}"),
    }
    Ok(())
}

/// The number of a phone that is paired.
fn known(remote: &Remote, id: &str) -> Result<u64> {
    let id = id.parse().context("a phone goes by its number: see phones")?;
    ensure!(remote.shown().phones.iter().any(|phone| phone.id == id), "no phone has that number: see phones");
    Ok(id)
}
