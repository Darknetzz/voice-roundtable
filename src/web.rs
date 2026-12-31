//! What seats look up on the web, while the Web plugin is on (`plugin/web.rs`). The app itself makes every
//! request (`fetch.rs`), wherever a seat's tools run: they only leave what they want in a folder of the app's
//! (`Asker`), which the engine looks through (`Desk`). So one place says which sites may be opened
//! (`Engine::site`), and the tools' process is given no settings.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

#[cfg(feature = "desk")]
mod fetch;
#[cfg(feature = "desk")]
pub use fetch::run;

/// The most one use of a tool may take, your answer in it: the CLIs give up on a tool after a minute.
pub const LIMIT: Duration = Duration::from_secs(55);
/// How long a seat waits for you to allow a site.
pub const WAIT: Duration = Duration::from_secs(38);
/// How often an answer is looked for.
const LOOK: Duration = Duration::from_millis(50);

/// How the app is started to find the text of a PDF from the web, whose file comes after it.
pub const PDF_FLAG: &str = "--read-pdf";

/// If the exe was started for that, print the text and say so: the caller then exits. It fails without a word where
/// there is none to be had.
pub fn read_if_asked() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|flag| flag != PDF_FLAG) {
        return false;
    }
    std::panic::set_hook(Box::new(|_| {}));
    let bytes = args.next().and_then(|file| std::fs::read(file).ok()).unwrap_or_default();
    let file = crate::attach::Attachment { name: String::new(), kind: crate::attach::Kind::Pdf, bytes };
    let Some(text) = crate::attach::text_of(&file) else { std::process::exit(1) };
    let _ = std::io::Write::write_all(&mut std::io::stdout(), text.as_bytes());
    true
}

/// This build has no web tools, and offers none (`plugin::is_built`).
#[cfg(not(feature = "desk"))]
pub fn run(_: &crate::config::Web, _: &str, _: &Value, _: &mut dyn FnMut(&str, &str) -> Result<()>) -> Result<String> {
    bail!("this build has no web tools")
}

/// A seat's way to the web: whose it is, as the app says and never the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Asker {
    /// The desk's folder.
    pub folder: PathBuf,
    /// The conversation (`engine::Key`).
    pub key: u64,
    pub seat: String,
    /// Whether there is a search server.
    pub search: bool,
}

/// What a seat's tool leaves for the app.
#[derive(Serialize, Deserialize)]
pub struct Asked {
    pub key: u64,
    pub seat: String,
    /// The tool, without the plugin's id.
    pub tool: String,
    pub arguments: Value,
}

/// Write a file that is seen whole or not at all.
fn put(path: &Path, text: &str) -> Result<()> {
    let part = path.with_extension("part");
    std::fs::write(&part, text)?;
    Ok(std::fs::rename(&part, path)?)
}

impl Asker {
    /// Have the app use a tool, and wait for what it says.
    pub fn call(&self, tool: &str, arguments: &Value) -> Result<String> {
        self.call_within(tool, arguments, LIMIT + Duration::from_secs(2))
    }

    fn call_within(&self, tool: &str, arguments: &Value, limit: Duration) -> Result<String> {
        let asked = Asked { key: self.key, seat: self.seat.clone(), tool: tool.into(), arguments: arguments.clone() };
        let file = self.folder.join(crate::config::new_id());
        let (question, answer) = (file.with_extension("ask"), file.with_extension("answer"));
        put(&question, &serde_json::to_string(&asked)?).ok().context("the web is off")?;
        let since = Instant::now();
        while since.elapsed() < limit {
            if let Ok(text) = std::fs::read_to_string(&answer) {
                let _ = std::fs::remove_file(&answer);
                let said: std::result::Result<String, String> = serde_json::from_str(&text)?;
                return said.map_err(anyhow::Error::msg);
            }
            std::thread::sleep(LOOK);
        }
        let _ = std::fs::remove_file(&question);
        bail!("it took too long")
    }
}

/// Where the answer to an `Asked` goes.
pub struct Reply(PathBuf);

impl Reply {
    pub fn send(self, said: Result<String>) {
        let said = said.map_err(|e| format!("{e:#}"));
        if let Ok(text) = serde_json::to_string(&said) {
            let _ = put(&self.0, &text);
        }
    }
}

/// The app's side: a folder of its own in the temp folder, gone with it.
pub struct Desk {
    pub folder: PathBuf,
}

impl Desk {
    pub fn open() -> Result<Desk> {
        let folder = std::env::temp_dir().join(format!("roundtable-web-{}", crate::config::new_id()));
        // Another user of the computer could ask, and read what was found.
        #[cfg(unix)]
        let made = std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&folder);
        #[cfg(not(unix))]
        let made = std::fs::create_dir(&folder);
        made.context("making a folder for the web tools")?;
        Ok(Desk { folder })
    }

    /// What was left since the last look, each once.
    pub fn taken(&self) -> Vec<(Asked, Reply)> {
        let Ok(files) = std::fs::read_dir(&self.folder) else { return Vec::new() };
        let asked = files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|e| e == "ask"));
        let read = |path: PathBuf| {
            let text = std::fs::read_to_string(&path).ok()?;
            let _ = std::fs::remove_file(&path);
            Some((serde_json::from_str(&text).ok()?, Reply(path.with_extension("answer"))))
        };
        asked.filter_map(read).collect()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A site a seat wants to open and you have not said yes or no to.
pub struct Ask {
    /// Names it for the page.
    pub id: u64,
    pub seat: String,
    pub site: String,
    /// The whole address, since it may say something too.
    pub url: String,
    pub since: Instant,
    /// Dropped without a word, the seat is told that you did not answer.
    pub answer: Sender<bool>,
}

impl Ask {
    pub fn new(seat: String, site: String, url: String, answer: Sender<bool>) -> Ask {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Ask { id: NEXT.fetch_add(1, Ordering::Relaxed), seat, site, url, since: Instant::now(), answer }
    }
}

/// What you say to one.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// While the conversation stays open.
    Now,
    /// In every conversation from now on.
    Always,
    No,
}

/// Whether a site is one of these: itself, or under one written `*.example.com`, which means that one too.
/// A `www.` is no part of a name.
pub fn listed(sites: &[String], site: &str) -> bool {
    let under = |all: &str| site.strip_suffix(all).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
    sites.iter().any(|one| one == site || one.strip_prefix("*.").is_some_and(under))
}

/// A site as typed or pasted in the settings: the name alone, with a port if it has one of its own. None for nothing.
pub fn site(typed: &str) -> Option<String> {
    let typed = typed.trim().to_lowercase();
    let rest = typed.split_once("://").map_or(typed.as_str(), |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default().trim_end_matches('.');
    let host = host.strip_prefix("www.").unwrap_or(host);
    let whole = !host.is_empty() && host != "*" && host != "*." && !host.contains(char::is_whitespace);
    whole.then(|| host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_site_is_itself_and_no_other() {
        let sites = ["example.com".to_string(), "*.wiki.org".into(), "nas:8080".into()];
        for yes in ["example.com", "wiki.org", "no.wiki.org", "a.b.wiki.org", "nas:8080"] {
            assert!(listed(&sites, yes), "{yes}");
        }
        for no in ["evil-example.com", "sub.example.com", "example.com.evil.org", "notwiki.org", "nas", "com", ""] {
            assert!(!listed(&sites, no), "{no}");
        }
    }

    #[test]
    fn a_site_is_read_off_what_is_typed() {
        for (typed, is) in [
            (" https://WWW.Example.com/a?b#c ", Some("example.com")),
            ("http://me:pw@nas:8080/", Some("nas:8080")),
            ("*.wiki.org", Some("*.wiki.org")),
            ("*", None),
            ("  ", None),
            ("two words", None),
        ] {
            assert_eq!(site(typed).as_deref(), is, "{typed}");
        }
    }

    #[test]
    fn what_a_seat_asks_reaches_the_app_once_and_is_answered() {
        let desk = Desk::open().unwrap();
        let asker = Asker { folder: desk.folder.clone(), key: 7, seat: "Ada".into(), search: false };
        let asking = |said: Result<String>| {
            let asker = asker.clone();
            let asked = std::thread::spawn(move || asker.call("fetch", &json!({ "url": "x" })));
            let (got, reply) = loop {
                if let Some(one) = desk.taken().pop() {
                    break one;
                }
                std::thread::sleep(LOOK);
            };
            assert_eq!((got.key, got.seat.as_str(), got.tool.as_str()), (7, "Ada", "fetch"));
            assert!(desk.taken().is_empty());
            reply.send(said);
            asked.join().unwrap()
        };
        assert_eq!(asking(Ok("a page".into())).unwrap(), "a page");
        assert_eq!(asking(Err(anyhow::anyhow!("no"))).unwrap_err().to_string(), "no");
        assert_eq!(std::fs::read_dir(&desk.folder).unwrap().count(), 0);
        assert!(asker.call_within("fetch", &Value::Null, Duration::ZERO).is_err());
        assert!(desk.taken().is_empty(), "nobody waits for it any more");
        let folder = desk.folder.clone();
        drop(desk);
        assert!(!folder.exists() && asker.call("fetch", &Value::Null).is_err());
    }
}
