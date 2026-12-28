//! Where replies come from. `Backend` is the seam: Claude, GPT and Grok are reached through
//! their command-line tools here, and `api.rs` implements the same trait for servers.

use crate::api::Api;
use crate::attach::{self, Attachment, Kind as FileKind};
use crate::config::{Agent, Mcp, Providers, Seat};
use crate::plugin::images::Drawn;
use crate::project::{self, Reach};
use crate::turns::{Held, Part, Turns, Usage, Used, Who};
use anyhow::{Context, Result, bail};
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

pub trait Backend: Send + Sync {
    /// Blocks until the model has answered. Returns early with an error once `cancel` is set.
    /// Each tool the model uses on the way goes into `used`, there even if the reply fails.
    fn reply(&self, system: &str, prompt: &Prompt, cancel: &AtomicBool, used: &Uses) -> Result<Answer>;

    /// The same, with `part` given what is written of the reply so far each time a sentence of it
    /// ends, by a backend that can tell. What this returns is still the reply.
    fn stream(
        &self,
        system: &str,
        prompt: &Prompt,
        cancel: &AtomicBool,
        used: &Uses,
        _part: &dyn Fn(&str),
    ) -> Result<Answer> {
        self.reply(system, prompt, cancel, used)
    }
}

/// A model's reply, the reasoning it showed on the way there (empty when it showed none) and the
/// tokens it took. The last two are kept for the page alone: no seat is sent them and they are
/// never spoken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub text: String,
    pub thought: String,
    /// The tokens it took, when the CLI or server said.
    pub usage: Option<Usage>,
    /// How full the model's context was, when that can be told.
    pub held: Option<Held>,
    /// The agent and model it is from (`Line::by`): put on by the engine.
    pub by: String,
    /// The pictures it asked for, taken out of its text and drawn by the engine.
    pub drawn: Drawn,
}

impl Answer {
    pub fn text(text: impl Into<String>) -> Answer {
        Answer { text: text.into(), ..Answer::default() }
    }
}

/// What one model is asked: the transcript as `Turns::prompt` wrote it, and the files attached
/// to the lines it shows, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Prompt {
    pub text: String,
    pub files: Vec<Attachment>,
    /// The same in turns, as `Turns::parts` wrote it, for a server that is sent them
    /// (`Provider::alternate`): the transcript, and what follows it.
    pub parts: Vec<Part>,
    pub tail: String,
}

impl Prompt {
    pub fn text(text: impl Into<String>) -> Prompt {
        Prompt { text: text.into(), ..Prompt::default() }
    }

    /// What `who` is asked now, in both forms, with no files yet.
    pub fn of(turns: &Turns, who: Who) -> Prompt {
        let (parts, tail) = turns.parts(who);
        Prompt { text: turns.prompt(who), files: Vec::new(), parts, tail }
    }

    /// The files a model is sent whole, by what it takes.
    pub fn whole(&self, takes: impl Fn(FileKind) -> bool) -> Vec<&Attachment> {
        self.files.iter().filter(|file| takes(file.kind)).collect()
    }

    /// The text it is shown: the files it is not sent whole, written out, then the transcript,
    /// so the latest message is the last thing it reads.
    pub fn written(&self, takes: impl Fn(FileKind) -> bool) -> String {
        format!("{}Call transcript so far:\n{}\n", attach::written(&self.files, takes), self.text)
    }
}

/// Base64, as images and PDFs travel in JSON.
pub fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Where a reply's tool uses are kept as they happen.
pub type Uses = Arc<Mutex<Vec<Used>>>;

/// Keep one more tool use.
pub fn record(used: &Uses, one: Used) {
    used.lock().unwrap_or_else(|e| e.into_inner()).push(one);
}

/// Codex's features that give a model tools of its own. Most are on unless turned off, and new
/// versions bring more: look through `codex features list` now and then.
const CODEX_TOOLS: [&str; 17] = [
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "hooks",
    "multi_agent",
    "view_image",
    "image_generation",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "in_app_browser",
    "computer_use",
    "memories",
    "goals",
    "sleep_tool",
    "tool_suggest",
];

/// The arguments that turn Codex's own tools off, given what `codex features list` and
/// `codex exec --help` print. Codex refuses to run with a feature or flag it does not know, so
/// an older one is told only of those it has. With no list to go by it is told of them all:
/// better no reply than a seat with tools.
fn codex_shut(features: &str, help: &str) -> Vec<String> {
    let known: Vec<&str> = features.lines().filter_map(|line| line.split_whitespace().next()).collect();
    let off = CODEX_TOOLS.iter().filter(|name| known.is_empty() || known.contains(name));
    let mut args: Vec<String> = off.flat_map(|name| ["--disable".to_string(), name.to_string()]).collect();
    if help.is_empty() || help.contains("--no-subagents") {
        args.push("--no-subagents".into());
    }
    args
}

/// The same for this Codex, which is asked what it has.
fn codex_shut_of(exe: &Path) -> Vec<String> {
    std::thread::scope(|scope| {
        let help = scope.spawn(|| codex_says(exe, &["exec", "--help"]));
        codex_shut(&codex_says(exe, &["features", "list"]), &help.join().unwrap_or_default())
    })
}

/// What Codex prints for these arguments, or nothing if it fails.
fn codex_says(exe: &Path, args: &[&str]) -> String {
    match run_child(quiet(exe).args(args), None, Duration::from_secs(10), None) {
        Ok(Ok(ran)) if ran.status.success() => ran.out,
        _ => String::new(),
    }
}

/// What a CLI says of its models. Asking takes no reply of any of them.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Offered {
    /// The one a seat that names none is answered by.
    pub default: Option<String>,
    pub models: Vec<Model>,
}

/// A model as its CLI is told it, and as the page shows it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Model {
    pub id: String,
    pub label: String,
}

/// What Claude is asked for its models with, on stdin: it answers and ends, with nothing sent to one.
const CLAUDE_ASKED: &str = r#"{"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}"#;

/// The models in Claude's answer to `CLAUDE_ASKED`. Its names stand for the latest of a kind, so
/// each is shown with the model it is now.
fn claude_offers(out: &str) -> Offered {
    let events = out.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    let answer = events.map(|event| event["response"]["response"]["models"].clone()).find(|models| models.is_array());
    let mut offered = Offered::default();
    for model in answer.iter().flat_map(|models| models.as_array()).flatten() {
        let Some(id) = model["value"].as_str() else { continue };
        let now = model["resolvedModel"].as_str().unwrap_or(id);
        if id == "default" {
            offered.default = model["resolvedModel"].as_str().map(String::from);
            continue;
        }
        let name = model["displayName"].as_str().unwrap_or(id);
        let label = if now == name { name.to_string() } else { format!("{name} · {now}") };
        offered.models.push(Model { id: id.to_string(), label });
    }
    offered
}

/// The models in what `codex debug models` prints, less those it hides. It marks no default: that is
/// the first of them by `priority`, as Codex itself picks it.
fn codex_offers(out: &str) -> Offered {
    let list: serde_json::Value = serde_json::from_str(out).unwrap_or_default();
    let models = list["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut shown: Vec<_> = models.iter().filter(|model| model["visibility"] == "list").collect();
    shown.sort_by_key(|model| model["priority"].as_i64().unwrap_or(i64::MAX));
    let ids = shown.iter().filter_map(|model| model["slug"].as_str());
    let models: Vec<Model> = ids.map(|id| Model { id: id.to_string(), label: id.to_string() }).collect();
    Offered { default: models.first().map(|model| model.id.clone()), models }
}

/// The models in what `grok models` prints: a line for the default, then one for each.
fn grok_offers(out: &str) -> Offered {
    let mut offered = Offered::default();
    for line in out.lines().map(str::trim) {
        if let Some(default) = line.strip_prefix("Default model:") {
            offered.default = Some(default.trim().to_string()).filter(|id| !id.is_empty());
        } else if let Some(id) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            let id = id.trim().trim_end_matches("(default)").trim_end();
            if !id.is_empty() && id != "default" {
                offered.models.push(Model { id: id.to_string(), label: id.to_string() });
            }
        }
    }
    offered
}

/// What Claude's CLI is signed in with, as the page names it. Never whose account or which key.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Login {
    /// Signed out.
    None,
    Subscription,
    /// A key that signing in at the Console made.
    Console,
    /// The key in `ANTHROPIC_API_KEY`.
    Variable,
    /// A key from the program its settings name.
    Helper,
    Token,
    /// Another company's cloud.
    Cloud,
}

/// What `claude auth status` says. None for what is not known here, such as a way of a later version.
fn claude_login(out: &str) -> Option<Login> {
    let said: serde_json::Value = serde_json::from_str(out).ok()?;
    if !said["loggedIn"].as_bool()? {
        return Some(Login::None);
    }
    Some(match (said["authMethod"].as_str()?, said["apiKeySource"].as_str()) {
        ("claude.ai", _) => Login::Subscription,
        ("api_key", Some("/login managed key")) => Login::Console,
        ("api_key", Some("ANTHROPIC_API_KEY")) => Login::Variable,
        ("api_key_helper", _) => Login::Helper,
        ("oauth_token", _) => Login::Token,
        ("third_party", _) => Login::Cloud,
        _ => return None,
    })
}

/// What a CLI has said of its models, shared by all that is set up from it.
#[derive(Default)]
struct Told {
    /// Whether it can say what it is signed in with, once that is known.
    says_login: OnceLock<bool>,
    offered: Mutex<Option<Offered>>,
    /// Held while it is asked, so that it is asked once.
    asking: Mutex<()>,
}

/// A model reached by starting its CLI once per reply.
#[derive(Clone)]
pub struct Cli {
    exe: PathBuf,
    args: Vec<String>,
    /// What turns Codex's own tools off (`codex_shut`), once it is known. Empty for the others.
    shut: Arc<OnceLock<Vec<String>>>,
    /// Its models, once it has been asked for them.
    told: Arc<Told>,
    /// Flag that selects the model, and the model. Empty leaves the CLI's default.
    model: (&'static str, String),
    /// How much it thinks before it answers (`effort`). Empty leaves the CLI's default.
    thinking: String,
    kind: Kind,
    timeout: Duration,
    /// The MCP servers this model may use. Empty, with nothing in `reach`, means plain conversation.
    connectors: Vec<Mcp>,
    /// What it may look at, through the app's own `project` server.
    reach: Reach,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Claude,
    Codex,
    Grok,
}

/// The arguments that have a CLI's model think this much before it answers: "low" to "max", or to
/// "xhigh" for Grok. None for a level the CLI does not take: Codex and Grok would refuse to run.
pub(crate) fn effort(kind: Kind, level: &str) -> Vec<String> {
    let level = level.trim().to_lowercase();
    let levels = ["low", "medium", "high", "xhigh", "max"];
    let taken = if kind == Kind::Grok { &levels[..4] } else { &levels[..] };
    if !taken.contains(&level.as_str()) {
        return Vec::new();
    }
    match kind {
        Kind::Claude => vec!["--effort".into(), level],
        Kind::Codex => vec!["-c".into(), format!("model_reasoning_effort=\"{level}\"")],
        Kind::Grok => vec!["--reasoning-effort".into(), level],
    }
}

/// Using tools takes longer than talking.
pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(150);

/// Where an agent's replies come from: its CLI, found once, or a server in `providers.toml`.
#[derive(Clone)]
pub enum Source {
    Cli(Box<Cli>),
    Api,
    /// What a test answers with, made from the seat and the timeout: nothing is started or sent.
    #[cfg(test)]
    Stub(fn(&Seat, u64) -> Arc<dyn Backend>),
}

impl Source {
    /// The agent's CLI set up for conversation, with no project files and no tools. An agent
    /// without one is reached at the server its seat names.
    pub fn of(agent: Agent) -> Result<Source> {
        Ok(match agent {
            Agent::Claude => Source::Cli(Box::new(Cli::claude()?)),
            Agent::Gpt => Source::Cli(Box::new(Cli::codex()?)),
            Agent::Grok => Source::Cli(Box::new(Cli::grok()?)),
            Agent::Gemini | Agent::Deepseek | Agent::Ollama | Agent::Custom => Source::Api,
        })
    }

    /// The backend of one seat: its model, and no tools but those of its connectors and the
    /// looking at what is in its reach.
    pub fn for_seat(
        &self,
        seat: &Seat,
        timeout_secs: u64,
        connectors: Vec<Mcp>,
        reach: Reach,
        providers: &Providers,
    ) -> Result<Arc<dyn Backend>> {
        let connectors = connectors.into_iter().map(Mcp::expanded).collect::<Result<Vec<_>>>()?;
        Ok(match self {
            Source::Cli(cli) => Arc::new(cli.for_seat(seat, timeout_secs, connectors, reach)),
            Source::Api => {
                let key = if seat.provider.is_empty() { seat.agent.key() } else { &seat.provider };
                let provider = providers.for_seat(seat).with_context(|| format!("no [{key}] in providers.toml"))?;
                let provider = provider.expanded().with_context(|| format!("[{key}] in providers.toml"))?;
                let api = Api::new(provider, &seat.model, timeout_secs, connectors)?;
                let api = api.ollama(seat.agent == Agent::Ollama);
                Arc::new(api.thinking(&seat.thinking).reach(reach))
            }
            #[cfg(test)]
            Source::Stub(make) => make(seat, timeout_secs),
        })
    }
}

impl Cli {
    /// The same CLI for one seat: its model, and no tools but those of its connectors and the
    /// looking at what is in its reach.
    fn for_seat(&self, seat: &Seat, timeout_secs: u64, connectors: Vec<Mcp>, reach: Reach) -> Cli {
        Cli { thinking: seat.thinking.clone(), connectors, reach, ..self.tuned(&seat.model, timeout_secs) }
    }

    /// Whether it has tools: then it has longer to answer.
    fn tooled(&self) -> bool {
        !self.connectors.is_empty() || !self.reach.is_empty()
    }

    fn claude() -> Result<Cli> {
        let exe = find("claude.exe").context("Claude Code (claude) was not found on PATH or in ~/.local/bin")?;
        let args = [
            "-p",
            "--tools",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--setting-sources",
            "",
            "--settings",
            r#"{"disableAllHooks":true,"showThinkingSummaries":true}"#,
            "--no-session-persistence",
        ];
        Ok(Cli {
            exe,
            args: args.map(String::from).to_vec(),
            shut: Arc::default(),
            told: Arc::default(),
            model: ("--model", String::new()),
            thinking: String::new(),
            kind: Kind::Claude,
            timeout: Duration::ZERO,
            connectors: Vec::new(),
            reach: Reach::default(),
        })
    }

    fn codex() -> Result<Cli> {
        let exe = find("codex.exe").or_else(codex_store_install).context(NO_CODEX)?;
        let args = [
            "exec",
            "--ephemeral",
            "--skip-git-repo-check",
            "--ignore-user-config",
            "--ignore-rules",
            "--sandbox",
            "read-only",
            "-c",
            "web_search=\"disabled\"",
            "-c",
            "project_doc_max_bytes=0",
        ];
        // Asking takes most of a second, so it is done beside the start of the app.
        let shut = Arc::new(OnceLock::new());
        let (told, asked) = (shut.clone(), exe.clone());
        std::thread::spawn(move || told.get_or_init(|| codex_shut_of(&asked)).len());
        Ok(Cli {
            exe,
            args: args.map(String::from).to_vec(),
            shut,
            told: Arc::default(),
            model: ("-m", String::new()),
            thinking: String::new(),
            kind: Kind::Codex,
            timeout: Duration::ZERO,
            connectors: Vec::new(),
            reach: Reach::default(),
        })
    }

    fn grok() -> Result<Cli> {
        let exe =
            find("grok.exe").or_else(|| in_home(".grok/bin/grok.exe")).context("Grok's CLI (grok) was not found")?;
        // Which tools it gets is said for each reply, in `connect`.
        let args = ["-p", "--disable-web-search", "--no-memory", "--no-subagents", "--no-plan"];
        Ok(Cli {
            exe,
            args: args.map(String::from).to_vec(),
            shut: Arc::default(),
            told: Arc::default(),
            model: ("-m", String::new()),
            thinking: String::new(),
            kind: Kind::Grok,
            timeout: Duration::ZERO,
            connectors: Vec::new(),
            reach: Reach::default(),
        })
    }

    /// The same CLI with another model and timeout.
    fn tuned(&self, model: &str, timeout_secs: u64) -> Cli {
        Cli {
            model: (self.model.0, model.trim().to_string()),
            timeout: Duration::from_secs(timeout_secs.max(5)),
            ..self.clone()
        }
    }
}

impl Cli {
    /// The models this CLI has and which one is its default, asked for the first time or `again`.
    /// Blocks for a second or two then.
    pub fn offered(&self, again: bool) -> Result<Offered> {
        let known = || self.told.offered.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let _asking = self.told.asking.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(offered) = known().filter(|_| !again) {
            return Ok(offered);
        }
        let mut command = quiet(&self.exe());
        command.current_dir(std::env::temp_dir());
        let mut input = None;
        match self.kind {
            // Started as for a reply: the settings it is run with say what its default is.
            Kind::Claude => {
                command.args(&self.args).args(["--input-format", "stream-json"]);
                command.args(["--output-format", "stream-json", "--verbose"]);
                input = Some(format!("{CLAUDE_ASKED}\n"));
            }
            Kind::Codex => drop(command.args(["debug", "models"])),
            Kind::Grok => drop(command.arg("models")),
        }
        let Ok(ran) = run_child(&mut command, input, Duration::from_secs(15), None)? else { bail!("timed out") };
        if !ran.status.success() {
            bail!("{}", ran.tail());
        }
        let offered = match self.kind {
            Kind::Claude => claude_offers(&ran.out),
            Kind::Codex => codex_offers(&ran.out),
            Kind::Grok => grok_offers(&ran.out),
        };
        if offered.models.is_empty() {
            bail!("it lists none");
        }
        *self.told.offered.lock().unwrap_or_else(|e| e.into_inner()) = Some(offered.clone());
        Ok(offered)
    }

    /// The model it answers with when a seat names none, if it has said so yet. Never waits.
    pub fn default_model(&self) -> Option<String> {
        self.told.offered.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.default.clone()
    }

    /// What it is signed in with, asked each time: that changes outside the app. Blocks for half a second. None for
    /// another CLI than Claude's, and where it does not say.
    pub fn login(&self) -> Option<Login> {
        if self.kind != Kind::Claude {
            return None;
        }
        let ask = |args: &[&str]| {
            let mut command = quiet(&self.exe());
            command.current_dir(std::env::temp_dir()).args(args);
            run_child(&mut command, None, Duration::from_secs(5), None).ok()?.ok()
        };
        // An older one takes words it does not know for something said to the model, but not beside --help.
        let known = || {
            ask(&["auth", "--help"]).is_some_and(|ran| ran.out.contains("claude auth") && ran.out.contains("status"))
        };
        if !self.told.says_login.get_or_init(known) {
            return None;
        }
        // Without the user's settings, as for a reply. It fails when it is signed out, and says so all the same.
        claude_login(&ask(&["--setting-sources=", "auth", "status"])?.out)
    }

    /// One that has said its default, for tests: there is no program behind it.
    #[cfg(test)]
    pub(crate) fn defaulting(default: &str) -> Cli {
        let offered = Offered { default: Some(default.into()), models: Vec::new() };
        Cli {
            exe: PathBuf::new(),
            args: Vec::new(),
            shut: Arc::default(),
            told: Arc::new(Told { offered: Mutex::new(Some(offered)), ..Told::default() }),
            model: ("-m", String::new()),
            thinking: String::new(),
            kind: Kind::Codex,
            timeout: Duration::ZERO,
            connectors: Vec::new(),
            reach: Reach::default(),
        }
    }
}

impl Backend for Cli {
    fn reply(&self, system: &str, prompt: &Prompt, cancel: &AtomicBool, used: &Uses) -> Result<Answer> {
        self.answer(system, prompt, cancel, used, None)
    }

    /// Codex does not show a reply before it is whole. With tools a model may write something
    /// before it uses one, which is no part of its reply: that is not known until the end.
    fn stream(
        &self,
        system: &str,
        prompt: &Prompt,
        cancel: &AtomicBool,
        used: &Uses,
        part: &dyn Fn(&str),
    ) -> Result<Answer> {
        let able = self.kind != Kind::Codex && !self.tooled();
        self.answer(system, prompt, cancel, used, able.then_some(part))
    }
}

impl Cli {
    /// One reply, in a temp folder of its own.
    fn answer(
        &self,
        system: &str,
        prompt: &Prompt,
        cancel: &AtomicBool,
        used: &Uses,
        part: Option<&dyn Fn(&str)>,
    ) -> Result<Answer> {
        static RUN: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "roundtable-{}-{}",
            std::process::id(),
            RUN.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        let result = self.run(&dir, system, prompt, cancel, used, part);
        let _ = std::fs::remove_dir_all(&dir);
        result
    }
}

impl Cli {
    /// Where the CLI is now. A Store update moves Codex to a new folder while the app runs,
    /// so it is looked up again once the old one is gone.
    fn exe(&self) -> PathBuf {
        static MOVED: Mutex<Option<PathBuf>> = Mutex::new(None);
        if self.kind != Kind::Codex || self.exe.is_file() {
            return self.exe.clone();
        }
        let mut moved = MOVED.lock().unwrap_or_else(|e| e.into_inner());
        if !moved.as_ref().is_some_and(|p| p.is_file()) {
            *moved = codex_store_install();
        }
        moved.clone().unwrap_or_else(|| self.exe.clone())
    }

    /// The files this CLI is sent whole: Claude images and PDFs, Codex images. Grok takes none.
    fn takes(&self, kind: FileKind) -> bool {
        match self.kind {
            Kind::Claude => kind != FileKind::Text,
            Kind::Codex => matches!(kind, FileKind::Image(_)),
            Kind::Grok => false,
        }
    }

    fn run(
        &self,
        dir: &Path,
        system: &str,
        prompt: &Prompt,
        cancel: &AtomicBool,
        used: &Uses,
        part: Option<&dyn Fn(&str)>,
    ) -> Result<Answer> {
        let exe = self.exe();
        let mut command = quiet(&exe);
        command.args(&self.args);
        if self.kind == Kind::Codex {
            command.args(self.shut.get_or_init(|| codex_shut_of(&exe)));
        }
        let takes = |kind| self.takes(kind);
        let mut input = prompt.written(takes);
        let whole = prompt.whole(takes);
        if !self.model.1.is_empty() {
            command.args([self.model.0, &self.model.1]);
        }
        command.args(effort(self.kind, &self.thinking));
        // Every CLI answers in events: they hold its reasoning, and the tools it used.
        command.args(match self.kind {
            Kind::Claude => &["--output-format", "stream-json", "--verbose"][..],
            Kind::Codex => &["--json"],
            Kind::Grok => &["--output-format", "stream-json"],
        });
        if part.is_some() {
            command.arg("--include-partial-messages");
        }
        let folder = self.connect(&mut command, dir)?;
        // Claude with files reads one JSON message.
        if self.kind == Kind::Claude && !whole.is_empty() {
            command.args(["--input-format", "stream-json"]);
            input = claude_message(&input, &whole);
        }
        // Codex reads images from files, put in the reply's own folder.
        if self.kind == Kind::Codex {
            for (i, file) in whole.iter().enumerate() {
                let ext = match file.kind {
                    FileKind::Image(mime) => mime.trim_start_matches("image/"),
                    _ => "bin",
                };
                let path = dir.join(format!("image-{i}.{ext}"));
                std::fs::write(&path, &file.bytes)?;
                command.arg(format!("--image={}", path.display()));
            }
        }
        // Claude and Grok take the instructions as an argument; Codex only reads stdin.
        if self.kind == Kind::Codex {
            command.arg("-");
            input = format!("{system}\n\n{input}");
        } else {
            command.args(["--system-prompt", system]);
        }
        command.current_dir(&folder);
        let limit = if self.tooled() { self.timeout.max(TOOL_TIMEOUT) } else { self.timeout };
        let mut sofar = SoFar::default();
        let mut follow = |line: &str| {
            if let Some(part) = part
                && sofar.add(self.kind, line)
            {
                part(&sofar.text);
            }
        };
        let told = part.is_some().then_some(&mut follow as &mut dyn FnMut(&str));
        let ran = match run_child_told(&mut command, Some(input), limit, Some(cancel), told)? {
            Ok(ran) => ran,
            Err(Cut::Late) => bail!("timed out"),
            Err(Cut::Cancelled) => bail!("cancelled"),
        };
        let reply = events_of(self.kind, &ran.out, used);
        if !ran.status.success() {
            bail!("{}", ran.tail());
        }
        reply.map(|mut answer| {
            // Codex does not say it with a reply.
            if let Some(held) = answer.held.as_mut().filter(|_| self.kind == Kind::Codex) {
                let default = if self.model.1.is_empty() { self.default_model() } else { None };
                held.window = codex_window(default.as_ref().unwrap_or(&self.model.1));
            }
            answer
        })
    }
}

impl Cli {
    /// Give the command this model's MCP servers, with only the listed tools allowed, and the
    /// app's own `project` server when there is something in its reach. Keys travel in a file in the
    /// reply's own folder or in the environment, never on the command line. Returns the folder
    /// to run in: the reply's own, but for Grok with tools.
    fn connect(&self, command: &mut Command, dir: &Path) -> Result<PathBuf> {
        if self.kind == Kind::Grok {
            // The user's own Claude and Cursor servers are none of a seat's business.
            command.env("GROK_CLAUDE_MCPS_ENABLED", "false").env("GROK_CURSOR_MCPS_ENABLED", "false");
            command.args(["--tools", if self.tooled() { "search_tool,use_tool" } else { "" }]);
        }
        if !self.tooled() {
            return Ok(dir.to_path_buf());
        }
        // The project server's command line holds names and folders, no secrets.
        let reader = if self.reach.is_empty() { None } else { Some(project::command(&self.reach)?) };
        let names = project::tool_names(&self.reach);
        match self.kind {
            Kind::Claude => {
                let mut servers: serde_json::Map<String, serde_json::Value> = self
                    .connectors
                    .iter()
                    .map(|c| {
                        (c.name.clone(), serde_json::json!({ "type": "http", "url": c.url, "headers": c.headers }))
                    })
                    .collect();
                if let Some((exe, args)) = &reader {
                    let server = serde_json::json!({ "type": "stdio", "command": exe, "args": args });
                    servers.insert(project::SERVER.into(), server);
                }
                let file = dir.join("mcp.json");
                std::fs::write(&file, serde_json::json!({ "mcpServers": servers }).to_string())?;
                command.arg("--mcp-config").arg(&file).arg("--allowedTools");
                for c in &self.connectors {
                    command.args(c.tools.iter().map(|tool| format!("mcp__{}__{tool}", c.name)));
                }
                command.args(names.iter().map(|tool| format!("mcp__{}__{tool}", project::SERVER)));
            }
            Kind::Codex => {
                let quoted = |text: &str| toml::Value::String(text.to_string()).to_string();
                for (i, c) in self.connectors.iter().enumerate() {
                    let key = format!("mcp_servers.{}", c.name);
                    // Codex reads each header's value from the environment variable named here.
                    let mut headers = Vec::new();
                    for (j, (name, value)) in c.headers.iter().enumerate() {
                        let variable = format!("ROUNDTABLE_MCP_{i}_{j}");
                        headers.push(format!("{} = {}", quoted(name), quoted(&variable)));
                        command.env(variable, value);
                    }
                    let tools: Vec<String> = c.tools.iter().map(|tool| quoted(tool)).collect();
                    command.args(["-c", &format!("{key}.url={}", quoted(&c.url))]);
                    command.args(["-c", &format!("{key}.env_http_headers={{ {} }}", headers.join(", "))]);
                    command.args(["-c", &format!("{key}.enabled_tools=[{}]", tools.join(", "))]);
                    for tool in &c.tools {
                        command.args(["-c", &format!("{key}.tools.{tool}.approval_mode=\"approve\"")]);
                    }
                }
                if let Some((exe, args)) = &reader {
                    let key = format!("mcp_servers.{}", project::SERVER);
                    let args: Vec<String> = args.iter().map(|arg| quoted(arg)).collect();
                    let tools: Vec<String> = names.iter().map(|tool| quoted(tool)).collect();
                    command.args(["-c", &format!("{key}.command={}", quoted(&exe.to_string_lossy()))]);
                    command.args(["-c", &format!("{key}.args=[{}]", args.join(", "))]);
                    command.args(["-c", &format!("{key}.enabled_tools=[{}]", tools.join(", "))]);
                    for tool in &names {
                        command.args(["-c", &format!("{key}.tools.{tool}.approval_mode=\"approve\"")]);
                    }
                }
            }
            Kind::Grok => {
                let (config, keys) = grok_config(&self.connectors, reader.as_ref());
                command.envs(keys);
                for c in &self.connectors {
                    for tool in &c.tools {
                        command.args(["--allow", &format!("MCPTool({}__{tool})", c.name)]);
                    }
                }
                for tool in &names {
                    command.args(["--allow", &format!("MCPTool({}__{tool})", project::SERVER)]);
                }
                // A tool that is not allowed stops the run; its events say so instead of passing
                // for a reply.
                command.arg("--trust");
                // Grok reads servers only from the config of a folder it trusts, and keeps a
                // list of those: one folder for the same servers, not one for each reply.
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                config.hash(&mut hasher);
                let folder = std::env::temp_dir().join(format!("roundtable-grok-{:016x}", hasher.finish()));
                std::fs::create_dir_all(folder.join(".grok"))?;
                std::fs::write(folder.join(".grok").join("config.toml"), config)?;
                return Ok(folder);
            }
        }
        Ok(dir.to_path_buf())
    }
}

/// Grok's config for these servers, and the environment variables its header values are read
/// from: the file itself holds no keys.
fn grok_config(connectors: &[Mcp], reader: Option<&(PathBuf, Vec<String>)>) -> (String, Vec<(String, String)>) {
    let quoted = |text: &str| toml::Value::String(text.to_string()).to_string();
    let (mut config, mut keys) = (String::new(), Vec::new());
    for (i, c) in connectors.iter().enumerate() {
        let mut headers = Vec::new();
        for (j, (name, value)) in c.headers.iter().enumerate() {
            let variable = format!("ROUNDTABLE_MCP_{i}_{j}");
            headers.push(format!("{} = {}", quoted(name), quoted(&format!("${{{variable}}}"))));
            keys.push((variable, value.clone()));
        }
        config += &format!("[mcp_servers.{}]\nurl = {}\n", c.name, quoted(&c.url));
        config += &format!("headers = {{ {} }}\n", headers.join(", "));
    }
    if let Some((exe, args)) = reader {
        let args: Vec<String> = args.iter().map(|arg| quoted(arg)).collect();
        config += &format!("[mcp_servers.{}]\ncommand = {}\n", project::SERVER, quoted(&exe.to_string_lossy()));
        config += &format!("args = [{}]\n", args.join(", "));
    }
    (config, keys)
}

/// The one user message Claude's `--input-format stream-json` reads: the text, then each image
/// and PDF as a base64 block.
fn claude_message(text: &str, files: &[&Attachment]) -> String {
    use serde_json::json;
    // The files first and the text last, so the latest message is what it reads last.
    let mut content = Vec::new();
    for file in files {
        let (kind, mime) = match file.kind {
            FileKind::Image(mime) => ("image", mime),
            _ => ("document", "application/pdf"),
        };
        let source = json!({ "type": "base64", "media_type": mime, "data": base64(&file.bytes) });
        let mut block = json!({ "type": kind, "source": source });
        if kind == "document" {
            block["title"] = json!(file.name);
        }
        content.push(block);
    }
    content.push(json!({ "type": "text", "text": text }));
    let message = json!({ "type": "user", "message": { "role": "user", "content": content } });
    format!("{message}\n")
}

/// The tokens in a `usage` object, `input` being the sum of those fields: none without one.
fn usage_of(usage: &serde_json::Value, input: &[&str], cached: &str, output: &str) -> Option<Usage> {
    let count = |name: &str| usage[name].as_u64().unwrap_or(0);
    usage.is_object().then(|| Usage {
        input: input.iter().map(|name| count(name)).sum(),
        cached: count(cached),
        output: count(output),
    })
}

/// What a run took, from Claude's `result` event: it counts what it read from the cache and what
/// it put there apart from the rest. Its `modelUsage` is of the whole session, so it is not used.
pub fn claude_usage(result: &serde_json::Value) -> Option<Usage> {
    let input = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"];
    usage_of(&result["usage"], &input, "cache_read_input_tokens", "output_tokens")
}

/// What a session took up to now, from Codex's `turn.completed` event: a resumed one counts on
/// from where it was.
pub fn codex_usage(event: &serde_json::Value) -> Option<Usage> {
    usage_of(&event["usage"], &["input_tokens"], "cached_input_tokens", "output_tokens")
}

/// What a run took, from Grok's `result` event: the cache is counted apart, as Claude's is.
fn grok_usage(result: &serde_json::Value) -> Option<Usage> {
    let input = ["inputTokens", "cacheReadTokens", "cacheWriteTokens"];
    usage_of(&result["usage"], &input, "cacheReadTokens", "outputTokens")
}

/// The most a model of Codex takes, from the list of models it keeps on disk. `None` for a model not
/// in it. Read once a run.
pub fn codex_window(model: &str) -> Option<u64> {
    static SIZES: OnceLock<std::collections::HashMap<String, u64>> = OnceLock::new();
    let sizes = SIZES.get_or_init(|| {
        let home = std::env::var_os("CODEX_HOME").map(|home| Path::new(&home).join("models_cache.json"));
        let file = home.or_else(|| in_home(".codex/models_cache.json"));
        codex_sizes(&file.and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default())
    });
    sizes.get(model.trim()).copied()
}

/// The context of each model in Codex's `models_cache.json`.
fn codex_sizes(list: &str) -> std::collections::HashMap<String, u64> {
    let list: serde_json::Value = serde_json::from_str(list).unwrap_or_default();
    let models = list["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    let size =
        |model: &serde_json::Value| Some((model["slug"].as_str()?.to_string(), model["context_window"].as_u64()?));
    models.iter().filter_map(size).collect()
}

/// The context of the model that answered, from the `modelUsage` of Claude's `result` event, which
/// may name a helper model too.
fn claude_window(result: &serde_json::Value, model: &str) -> Option<u64> {
    let models = result["modelUsage"].as_object()?;
    let named = models.iter().find(|(name, usage)| *name == model || usage["canonicalModel"] == model);
    let only = || models.iter().next().filter(|_| models.len() == 1);
    named.or_else(only)?.1["contextWindow"].as_u64()
}

/// A reply as it is being written, from the pieces `--include-partial-messages` adds to the events.
#[derive(Default)]
struct SoFar {
    text: String,
    /// How many sentences had ended in it.
    ends: usize,
}

impl SoFar {
    /// Take in an event. True when another sentence has ended: a space after its full stop.
    fn add(&mut self, kind: Kind, line: &str) -> bool {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else { return false };
        let piece = match (kind, event["type"].as_str()) {
            (Kind::Claude, Some("stream_event")) => event["event"]["delta"]["text"].as_str(),
            // A piece has a time; the whole message that comes after them has none.
            (Kind::Grok, Some("assistant")) if !event["timestamp_ms"].is_null() => {
                event["message"]["content"][0]["text"].as_str()
            }
            _ => None,
        };
        self.text.push_str(piece.unwrap_or(""));
        let mut chars = self.text.chars().peekable();
        let mut ends = 0;
        while let Some(c) = chars.next() {
            ends += usize::from(matches!(c, '.' | '!' | '?') && chars.peek().is_some_and(|n| n.is_whitespace()));
        }
        std::mem::replace(&mut self.ends, ends) < ends
    }
}

/// The reply in the events a CLI prints, one JSON object a line: Claude's and Grok's
/// `stream-json`, Codex's `--json`, with the reasoning they show: Claude's `thinking` parts, Grok's
/// `thinking` deltas, Codex's `reasoning` items. Each tool it used goes into `used`, with why it
/// failed if it did.
fn events_of(kind: Kind, out: &str, used: &Uses) -> Result<Answer> {
    use serde_json::Value;
    let text = |content: &Value| match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    };
    // Claude names a tool `mcp__server__tool` when it asks, and says how it went in a later event.
    let mut asked: Vec<(String, String)> = Vec::new();
    let mut reply = None;
    let mut usage = None;
    // What Claude's last request sent, the model that got it, and the context that model has.
    let (mut sent, mut model, mut window) = (None, String::new(), None);
    // Codex and Grok count all requests of a run together, so one that used a tool does not say
    // how much its last one held.
    let mut rounds = false;
    // Grok's result runs together all it wrote, what it said before using a tool too: its last
    // message is the reply.
    let mut last = None;
    let mut thoughts: Vec<String> = Vec::new();
    // Grok streams its thinking in pieces; `completed` ends one stretch of it.
    let mut thinking = String::new();
    let think = |thought: &str, thoughts: &mut Vec<String>| {
        let thought = thought.trim();
        if !thought.is_empty() {
            thoughts.push(thought.to_string());
        }
    };
    for event in out.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
        let parts = event["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
        match (kind, event["type"].as_str().unwrap_or("")) {
            (Kind::Claude, "assistant") => {
                if let Some(took) = claude_usage(&event["message"]) {
                    sent = Some(took.input);
                    model = event["message"]["model"].as_str().unwrap_or("").to_string();
                }
                for part in parts.iter().filter(|p| p["type"] == "thinking") {
                    think(part["thinking"].as_str().unwrap_or(""), &mut thoughts);
                }
                for part in parts.iter().filter(|p| p["type"] == "tool_use") {
                    let id = part["id"].as_str().unwrap_or("").to_string();
                    asked.push((id, part["name"].as_str().unwrap_or("").to_string()));
                }
            }
            (Kind::Claude, "user") => {
                for part in parts.iter().filter(|p| p["type"] == "tool_result") {
                    let Some((_, name)) = asked.iter().find(|(id, _)| part["tool_use_id"] == id.as_str()) else {
                        continue;
                    };
                    let name = name.strip_prefix("mcp__").unwrap_or(name);
                    let (server, tool) = name.split_once("__").unwrap_or(("", name));
                    let failed = part["is_error"].as_bool().unwrap_or(false).then(|| text(&part["content"]));
                    record(used, Used { server: server.into(), tool: tool.into(), failed });
                }
            }
            // Grok calls every tool through its own `use_tool`, after finding it with `search_tool`.
            (Kind::Grok, "tool_call") if event["subtype"] == "completed" => {
                rounds = true;
                let function = &event["tool_call"]["function"];
                if function["name"] != "use_tool" {
                    continue;
                }
                let asked: Value =
                    serde_json::from_str(function["arguments"].as_str().unwrap_or("")).unwrap_or_default();
                let name = asked["tool_name"].as_str().unwrap_or("");
                let (server, tool) = name.split_once("__").unwrap_or(("", name));
                let error = &function["result"]["error"];
                // Its error text repeats itself as JSON on the next line.
                let failed = (!error.is_null()).then(|| match &error["output"] {
                    Value::String(why) => why.lines().next().unwrap_or("").to_string(),
                    output => output["Error"]
                        .as_str()
                        .map_or_else(|| output.to_string(), |why| why.lines().next().unwrap_or("").to_string()),
                });
                record(used, Used { server: server.into(), tool: tool.into(), failed });
            }
            (Kind::Grok, "thinking") if event["subtype"] == "delta" => {
                thinking.push_str(event["text"].as_str().unwrap_or(""))
            }
            (Kind::Grok, "thinking") => think(&std::mem::take(&mut thinking), &mut thoughts),
            (Kind::Grok, "assistant") => last = Some(text(&event["message"]["content"])),
            (Kind::Claude | Kind::Grok, "result") => {
                usage = if kind == Kind::Grok { grok_usage(&event) } else { claude_usage(&event) };
                window = if kind == Kind::Claude { claude_window(&event, &model) } else { None };
                let said = if kind == Kind::Grok {
                    last.as_deref().or(event["result"].as_str())
                } else {
                    event["result"].as_str()
                };
                reply = Some(match said {
                    Some(said) if !event["is_error"].as_bool().unwrap_or(false) => Ok(said.to_string()),
                    // Grok stops so when it tries a tool it is not allowed.
                    _ if kind == Kind::Grok => {
                        Err(anyhow::anyhow!("stopped before answering: it may have tried a tool it is not allowed"))
                    }
                    said => Err(anyhow::anyhow!("{}", said.unwrap_or("stopped before answering"))),
                });
            }
            (Kind::Codex, "turn.completed") => usage = codex_usage(&event),
            (Kind::Codex, "item.completed") => {
                let item = &event["item"];
                match item["type"].as_str().unwrap_or("") {
                    "mcp_tool_call" => {
                        rounds = true;
                        // A tool that reported an error says why in its result; a call that never
                        // reached it, in `error`.
                        let why = || match item["error"]["message"].as_str() {
                            Some(why) => why.to_string(),
                            None => text(&item["result"]["content"]),
                        };
                        let failed = (item["status"] != "completed").then(why);
                        let (server, tool) = (item["server"].as_str(), item["tool"].as_str());
                        let (server, tool) = (server.unwrap_or("").into(), tool.unwrap_or("").into());
                        record(used, Used { server, tool, failed });
                    }
                    "agent_message" => reply = item["text"].as_str().map(|said| Ok(said.to_string())),
                    "reasoning" => think(item["text"].as_str().unwrap_or(""), &mut thoughts),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    think(&thinking, &mut thoughts);
    let text = reply.unwrap_or_else(|| Err(anyhow::anyhow!("the answer had no reply in it")))?;
    let tokens = if kind == Kind::Claude { sent } else { usage.filter(|_| !rounds).map(|u| u.input) };
    let held = tokens.map(|tokens| Held { tokens, window });
    Ok(Answer { text, thought: thoughts.join("\n\n"), usage, held, ..Answer::default() })
}

/// Whether a child process is started without this environment variable: a Claude Code
/// session's own variables break a nested `claude` login.
pub fn withholds(name: &str) -> bool {
    name.to_uppercase().starts_with("CLAUDE")
}

/// The variables of this process that no child gets.
pub fn withheld() -> Vec<std::ffi::OsString> {
    std::env::vars_os().map(|(key, _)| key).filter(|key| withholds(&key.to_string_lossy())).collect()
}

/// A command that does not flash a console window, and that gets none of the variables in
/// `withheld`.
pub fn quiet(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    for key in withheld() {
        command.env_remove(key);
    }
    command
}

/// What a child process ended with, and all it printed.
pub(crate) struct Ran {
    pub status: std::process::ExitStatus,
    pub out: String,
    pub err: String,
}

impl Ran {
    /// The end of what it said went wrong: its errors, or its output when it printed none.
    pub fn tail(&self) -> String {
        let detail = if self.err.trim().is_empty() { self.out.trim() } else { self.err.trim() };
        detail.chars().skip(detail.chars().count().saturating_sub(300)).collect()
    }
}

/// Why a child process was killed before it ended.
#[derive(Debug, PartialEq)]
pub(crate) enum Cut {
    Late,
    Cancelled,
}

/// Start `command`, write it `input` if there is any, and wait for it to end while reading
/// what it prints. It is killed once `limit` has passed or `cancel` is set.
pub(crate) fn run_child(
    command: &mut Command,
    input: Option<String>,
    limit: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<std::result::Result<Ran, Cut>> {
    run_child_told(command, input, limit, cancel, None)
}

/// The same, with each line it prints given to `told` as it comes.
fn run_child_told(
    command: &mut Command,
    input: Option<String>,
    limit: Duration,
    cancel: Option<&AtomicBool>,
    mut told: Option<&mut dyn FnMut(&str)>,
) -> Result<std::result::Result<Ran, Cut>> {
    let exe = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {exe}"))?;
    let writer = input.zip(child.stdin.take()).map(|(input, mut stdin)| {
        // Dropped when written, so the child reads the end of it.
        std::thread::spawn(move || stdin.write_all(input.as_bytes()))
    });
    fn drain(
        pipe: Option<impl Read + Send + 'static>,
        lines: Option<mpsc::Sender<String>>,
    ) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            match (pipe, lines) {
                (Some(pipe), Some(lines)) => {
                    let mut pipe = BufReader::new(pipe);
                    let mut from = 0;
                    while pipe.read_until(b'\n', &mut bytes).is_ok_and(|read| read > 0) {
                        let _ = lines.send(String::from_utf8_lossy(&bytes[from..]).into_owned());
                        from = bytes.len();
                    }
                }
                (Some(mut pipe), None) => {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                (None, _) => {}
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    }
    let (send, lines) = mpsc::channel();
    let out = drain(child.stdout.take(), told.is_some().then_some(send));
    let err = drain(child.stderr.take(), None);
    let started = Instant::now();
    let status = loop {
        if let Some(told) = &mut told {
            lines.try_iter().for_each(|line| told(&line));
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let late = started.elapsed() > limit;
        if late || cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Err(if late { Cut::Late } else { Cut::Cancelled }));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    Ok(Ok(Ran { status, out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default() }))
}

/// Where Codex was looked for.
pub(crate) const NO_CODEX: &str = if cfg!(windows) {
    "Codex (codex) was not found on PATH or as the Codex Store app"
} else {
    "Codex (codex) was not found on PATH or in ~/.local/bin"
};

/// The file this program was started from. Asked once, at the start: on Linux the answer follows the file when an
/// update moves it aside, and what is started later must be the one in its place, as it is on Windows.
pub fn own_exe() -> std::io::Result<PathBuf> {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    if let Some(exe) = EXE.get() {
        return Ok(exe.clone());
    }
    let exe = std::env::current_exe()?;
    Ok(EXE.get_or_init(|| exe).clone())
}

/// A program by its file name on Windows, where the PATH or the home folder has it.
pub(crate) fn find(exe: &str) -> Option<PathBuf> {
    let exe = here(exe);
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file());
    on_path.or_else(|| in_home(&format!(".local/bin/{exe}")))
}

/// What a program of Windows is called on this system.
fn here(exe: &str) -> &str {
    if cfg!(windows) { exe } else { exe.trim_end_matches(".exe") }
}

fn in_home(file: &str) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(Path::new(&home).join(here(file))).filter(|p| p.is_file())
}

/// Codex from the Microsoft Store is not on PATH. Asked at startup, and again if it moves.
pub(crate) fn codex_store_install() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let out = quiet(Path::new("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", "(Get-AppxPackage OpenAI.Codex).InstallLocation"])
        .output()
        .ok()?;
    let location = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if location.is_empty() {
        return None;
    }
    Some(Path::new(&location).join("app").join("resources").join("codex.exe")).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::{Told, system_prompt};

    #[test]
    fn claude_reads_images_and_pdfs_as_blocks_of_one_message() {
        let file = |name: &str, kind, bytes: &[u8]| Attachment { name: name.into(), kind, bytes: bytes.to_vec() };
        let (png, pdf) = (file("a.png", FileKind::Image("image/png"), b"png"), file("b.pdf", FileKind::Pdf, b"%PDF-"));
        let sent = claude_message("Call transcript so far:\nMe: look\n", &[&png, &pdf]);
        assert!(sent.ends_with('\n') && sent.lines().count() == 1);
        let message: serde_json::Value = serde_json::from_str(&sent).unwrap();
        let content = &message["message"]["content"];
        assert_eq!(message["type"], "user");
        assert_eq!(content[0]["source"]["media_type"], "image/png");
        assert_eq!(content[0]["source"]["data"], "cG5n");
        assert_eq!((content[1]["type"].as_str(), content[1]["title"].as_str()), (Some("document"), Some("b.pdf")));
        assert_eq!(content[2]["text"], "Call transcript so far:\nMe: look\n");
    }

    #[test]
    fn each_cli_is_told_how_much_to_think_in_its_own_words() {
        assert_eq!(effort(Kind::Claude, " Max "), ["--effort", "max"]);
        assert_eq!(effort(Kind::Codex, "low"), ["-c", "model_reasoning_effort=\"low\""]);
        assert_eq!(effort(Kind::Grok, "xhigh"), ["--reasoning-effort", "xhigh"]);
        for (kind, level) in [(Kind::Claude, ""), (Kind::Codex, "none"), (Kind::Grok, "max"), (Kind::Codex, "a\"b")] {
            assert!(effort(kind, level).is_empty(), "{level}");
        }
    }

    #[test]
    fn each_cli_says_which_models_it_has() {
        let model = |id: &str, label: &str| Model { id: id.into(), label: label.into() };
        let claude = r#"{"type":"system"}
{"type":"control_response","response":{"subtype":"success","response":{"models":[
{"value":"default","resolvedModel":"claude-big-2","displayName":"Default (recommended)"},
{"value":"big","resolvedModel":"claude-big-2","displayName":"Big"},
{"value":"claude-old-1","displayName":"claude-old-1"}]}}}"#;
        // One event is one line.
        let offered = claude_offers(&claude.replace(",\n", ",").replace("[\n", "["));
        assert_eq!(offered.default.as_deref(), Some("claude-big-2"));
        assert_eq!(offered.models, [model("big", "Big · claude-big-2"), model("claude-old-1", "claude-old-1")]);

        let codex = r#"{"models":[
            {"slug":"second","visibility":"list","priority":3},
            {"slug":"hidden","visibility":"hide","priority":1},
            {"slug":"first","visibility":"list","priority":2}]}"#;
        let offered = codex_offers(codex);
        assert_eq!(offered.default.as_deref(), Some("first"));
        assert_eq!(offered.models, [model("first", "first"), model("second", "second")]);

        let grok = "You are logged in.\r\n\r\nDefault model: grok-b\r\n\r\nAvailable models:\r\n  - default\r\n  * grok-b (default)\r\n  - grok-a\r\n";
        let offered = grok_offers(grok);
        assert_eq!(offered.default.as_deref(), Some("grok-b"));
        assert_eq!(offered.models, [model("grok-b", "grok-b"), model("grok-a", "grok-a")]);

        for read in [claude_offers, codex_offers, grok_offers] {
            for broken in ["", "{", "[]", "Not signed in", r#"{"models":3}"#] {
                assert_eq!(read(broken), Offered::default(), "{broken}");
            }
        }
    }

    #[test]
    fn claude_says_what_it_is_signed_in_with() {
        let says = |method: &str, source: &str| {
            let source = if source.is_empty() { String::new() } else { format!(r#","apiKeySource":"{source}""#) };
            claude_login(&format!("{{\n\"loggedIn\":true,\"authMethod\":\"{method}\"{source}\n}}\n"))
        };
        assert_eq!(claude_login(r#"{"loggedIn":false,"authMethod":"none"}"#), Some(Login::None));
        assert_eq!(says("claude.ai", ""), Some(Login::Subscription));
        assert_eq!(says("api_key", "/login managed key"), Some(Login::Console));
        assert_eq!(says("api_key", "ANTHROPIC_API_KEY"), Some(Login::Variable));
        assert_eq!(says("api_key_helper", "apiKeyHelper"), Some(Login::Helper));
        assert_eq!(says("oauth_token", ""), Some(Login::Token));
        assert_eq!(says("third_party", ""), Some(Login::Cloud));
        assert_eq!(says("something new", ""), None);
        for broken in ["", "{", "[]", "Not signed in", r#"{"loggedIn":"yes"}"#] {
            assert_eq!(claude_login(broken), None, "{broken}");
        }
    }

    #[test]
    fn codex_is_told_to_turn_off_the_tools_it_knows() {
        let all = codex_shut("", "");
        assert_eq!(all.len(), CODEX_TOOLS.len() * 2 + 1);
        let older = codex_shut("shell_tool   stable  true\npets   stable  true\n", "--disable <FEATURE>");
        assert_eq!(older, ["--disable", "shell_tool"]);
        let newer = codex_shut("view_image  stable  true\n", "      --no-subagents\n");
        assert_eq!(newer, ["--disable", "view_image", "--no-subagents"]);
    }

    #[test]
    fn groks_config_holds_no_keys() {
        let chess = Mcp {
            name: "chess".into(),
            url: "https://chess.example/mcp".into(),
            tools: vec!["make_move".into()],
            headers: [("X-Api-Key".to_string(), "secret".to_string())].into(),
        };
        let (config, keys) = grok_config(&[chess], None);
        assert!(!config.contains("secret"), "{config}");
        assert_eq!(keys, [("ROUNDTABLE_MCP_0_0".to_string(), "secret".to_string())]);
        let read: toml::Table = config.parse().unwrap();
        let server = &read["mcp_servers"]["chess"];
        assert_eq!(server["url"].as_str(), Some("https://chess.example/mcp"));
        assert_eq!(server["headers"]["X-Api-Key"].as_str(), Some("${ROUNDTABLE_MCP_0_0}"));
    }

    #[test]
    fn a_seat_with_projects_reads_them_through_the_project_server_alone() {
        let projects = [crate::project::Project::new("app", Path::new("D:/Git/app"))];
        let dir = std::env::temp_dir().join(format!("roundtable-flags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let past = crate::history::Past { folder: "D:/kept".into(), current: Some(7), me: "Ada".into() };
        let code = Reach { projects: projects.to_vec(), plugins: vec!["git".into()], ..Reach::default() };
        let cli = |kind, reach: &Reach| Cli {
            exe: PathBuf::from("x.exe"),
            args: Vec::new(),
            shut: Arc::default(),
            told: Arc::default(),
            model: ("-m", String::new()),
            thinking: String::new(),
            kind,
            timeout: Duration::ZERO,
            connectors: Vec::new(),
            reach: reach.clone(),
        };
        let given = |kind, reach: &Reach| {
            let mut command = Command::new("x");
            let folder = cli(kind, reach).connect(&mut command, &dir).unwrap();
            let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            (folder, args.join(" "))
        };
        // The other conversations alone: their two tools, and none of the projects'.
        let kept = Reach { past: Some(past), plugins: vec!["git".into()], ..Reach::default() };
        for kind in [Kind::Claude, Kind::Codex, Kind::Grok] {
            let (folder, line) = given(kind, &kept);
            assert!(line.contains("conversations_search") && line.contains("conversations_read"), "{line}");
            assert!(!line.contains("project__read") && !line.contains("git_status"), "{line}");
            let config = match kind {
                Kind::Claude => std::fs::read_to_string(dir.join("mcp.json")).unwrap(),
                Kind::Codex => line,
                Kind::Grok => std::fs::read_to_string(folder.join(".grok").join("config.toml")).unwrap(),
            };
            assert!(config.contains("--conversations") && config.contains("D:/kept"), "{config}");
            if kind == Kind::Grok {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
        let args = |kind| given(kind, &code);
        let (_, claude) = args(Kind::Claude);
        assert!(
            claude.contains(
                "--allowedTools mcp__project__list mcp__project__read mcp__project__search mcp__project__git_status"
            ),
            "{claude}"
        );
        let config = std::fs::read_to_string(dir.join("mcp.json")).unwrap();
        assert!(config.contains(r#""type":"stdio""#) && config.contains("--serve-project"), "{config}");
        let (_, codex) = args(Kind::Codex);
        assert!(
            codex.contains("mcp_servers.project.enabled_tools=[\"list\", \"read\", \"search\", \"git_status\""),
            "{codex}"
        );
        assert!(codex.contains("--plugin") && codex.contains("git"), "{codex}");
        let (folder, grok) = args(Kind::Grok);
        assert!(grok.contains("--tools search_tool,use_tool") && grok.contains("MCPTool(project__read)"), "{grok}");
        let config = std::fs::read_to_string(folder.join(".grok").join("config.toml")).unwrap();
        assert!(config.contains("[mcp_servers.project]") && config.contains("D:/Git/app"), "{config}");
        // No built-in tool of any CLI is let in.
        for line in [&claude, &codex, &grok] {
            assert!(
                !["Read", "Edit", "Write", "Bash", "shell"].iter().any(|t| line.split(' ').any(|w| w == *t)),
                "{line}"
            );
        }
        let told = system_prompt(
            Who::new("Claude"),
            &Told { human: "Ada", language: "English", projects: &["app".into()], ..Told::default() },
        );
        assert!(told.contains("the project tools") && told.contains("You cannot change it"), "{told}");
        assert!(told.contains("You may use the project tools"), "{told}");
        assert!(!told.contains("earlier conversations"), "{told}");
        assert!(!told.contains("<task"), "with hand-off off it is not told of it: {told}");
        let told =
            Told { human: "Ada", language: "English", projects: &["app".into()], handoff: true, ..Told::default() };
        assert!(system_prompt(Who::new("Claude"), &told).contains("by their path. To have code changed, write <task"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_reply_is_followed_sentence_by_sentence_as_it_is_written() {
        let follow = |kind, events: &[&str]| {
            let mut sofar = SoFar::default();
            let mut parts = Vec::new();
            for line in events {
                if sofar.add(kind, line) {
                    parts.push(sofar.text.clone());
                }
            }
            (parts, events_of(kind, &events.join("\n"), &Uses::default()).unwrap())
        };
        let claude = [
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Birds. Yes. "}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Herons wade. They h"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"unt fish."}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":" @me"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Herons wade. They hunt fish. @me"}]}}"#,
            r#"{"type":"result","result":"Herons wade. They hunt fish. @me","is_error":false}"#,
        ];
        let (parts, answer) = follow(Kind::Claude, &claude);
        assert_eq!(parts, ["Herons wade. They h", "Herons wade. They hunt fish. @me"]);
        assert_eq!(answer, Answer::text("Herons wade. They hunt fish. @me"));
        let grok = [
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Herons wade."}]},"timestamp_ms":1}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":" They"}]},"timestamp_ms":2}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Herons wade. They"}]}}"#,
            r#"{"type":"result","result":"Herons wade. They","is_error":false}"#,
        ];
        let (parts, answer) = follow(Kind::Grok, &grok);
        assert_eq!(parts, ["Herons wade. They"]);
        assert_eq!(answer, Answer::text("Herons wade. They"));
    }

    #[test]
    fn each_cli_s_reasoning_is_read_beside_its_reply() {
        let answer = |kind, events: &[&str]| events_of(kind, &events.join("\n"), &Uses::default()).unwrap();
        let claude = answer(
            Kind::Claude,
            &[
                r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"Twelve primes.","signature":"x"}]}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"","signature":"y"},{"type":"text","text":"12"}]}}"#,
                r#"{"type":"result","result":"12","is_error":false}"#,
            ],
        );
        assert_eq!(claude, Answer { text: "12".into(), thought: "Twelve primes.".into(), ..Answer::default() });
        let grok = answer(
            Kind::Grok,
            &[
                r#"{"type":"thinking","subtype":"delta","text":"The"}"#,
                r#"{"type":"thinking","subtype":"delta","text":" user asks."}"#,
                r#"{"type":"thinking","subtype":"completed"}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"No."}]}}"#,
                r#"{"type":"result","result":"No.","is_error":false}"#,
            ],
        );
        assert_eq!(grok, Answer { text: "No.".into(), thought: "The user asks.".into(), ..Answer::default() });
        let codex = answer(
            Kind::Codex,
            &[
                r#"{"type":"item.completed","item":{"type":"reasoning","text":"**Counting**"}}"#,
                r#"{"type":"item.completed","item":{"type":"agent_message","text":"12"}}"#,
            ],
        );
        assert_eq!(codex, Answer { text: "12".into(), thought: "**Counting**".into(), ..Answer::default() });
        let plain = answer(Kind::Codex, &[r#"{"type":"item.completed","item":{"type":"agent_message","text":"12"}}"#]);
        assert_eq!(plain, Answer::text("12"));
    }

    #[test]
    fn the_tokens_each_cli_counts_are_read_alike() {
        let used = |kind, events: &[&str]| events_of(kind, &events.join("\n"), &Uses::default()).unwrap().usage;
        let claude = r#"{"type":"result","result":"Hi!","is_error":false,"usage":{"input_tokens":2,"cache_creation_input_tokens":4073,"cache_read_input_tokens":649,"output_tokens":12}}"#;
        assert_eq!(used(Kind::Claude, &[claude]), Some(Usage { input: 4724, cached: 649, output: 12 }));
        let grok = r#"{"type":"result","result":"Hi.","is_error":false,"usage":{"inputTokens":17083,"outputTokens":40,"cacheReadTokens":6784,"cacheWriteTokens":0,"reasoningTokens":30}}"#;
        assert_eq!(used(Kind::Grok, &[grok]), Some(Usage { input: 23867, cached: 6784, output: 40 }));
        let codex = [
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Hi."}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":18821,"cached_input_tokens":11264,"cache_write_input_tokens":0,"output_tokens":11,"reasoning_output_tokens":0}}"#,
        ];
        assert_eq!(used(Kind::Codex, &codex), Some(Usage { input: 18821, cached: 11264, output: 11 }));
        assert_eq!(used(Kind::Codex, &codex[..1]), None);
    }

    #[test]
    fn what_the_last_request_held_is_not_the_sum_of_a_run() {
        let held = |kind, events: &[&str]| events_of(kind, &events.join("\n"), &Uses::default()).unwrap().held;
        let asks = r#"{"type":"assistant","message":{"model":"opus-x","content":[],"usage":{"input_tokens":2,"cache_creation_input_tokens":100,"cache_read_input_tokens":0}}}"#;
        let says = r#"{"type":"assistant","message":{"model":"opus-x","content":[],"usage":{"input_tokens":3,"cache_creation_input_tokens":50,"cache_read_input_tokens":100}}}"#;
        let done = r#"{"type":"result","result":"Hi!","usage":{"input_tokens":5,"cache_creation_input_tokens":150,"cache_read_input_tokens":100},"modelUsage":{"helper":{"contextWindow":200000},"opus-x":{"contextWindow":1000000}}}"#;
        assert_eq!(held(Kind::Claude, &[asks, says, done]), Some(Held { tokens: 153, window: Some(1_000_000) }));
        // An older Claude Code that does not say, and one helper model too many to tell.
        let silent = r#"{"type":"result","result":"Hi!"}"#;
        assert_eq!(held(Kind::Claude, &[says, silent]), Some(Held { tokens: 153, window: None }));
        assert_eq!(held(Kind::Claude, &[silent]), None);

        let said = r#"{"type":"item.completed","item":{"type":"agent_message","text":"Hi."}}"#;
        let tool =
            r#"{"type":"item.completed","item":{"type":"mcp_tool_call","server":"a","tool":"b","status":"completed"}}"#;
        let turn = r#"{"type":"turn.completed","usage":{"input_tokens":18821,"cached_input_tokens":11264,"output_tokens":11}}"#;
        assert_eq!(held(Kind::Codex, &[said, turn]), Some(Held { tokens: 18821, window: None }));
        assert_eq!(held(Kind::Codex, &[tool, said, turn]), None);

        let call = r#"{"type":"tool_call","subtype":"completed","tool_call":{"function":{"name":"search_tool"}}}"#;
        let grok = r#"{"type":"result","result":"Hi.","usage":{"inputTokens":10,"cacheReadTokens":5}}"#;
        assert_eq!(held(Kind::Grok, &[grok]), Some(Held { tokens: 15, window: None }));
        assert_eq!(held(Kind::Grok, &[call, grok]), None);
    }

    #[test]
    fn codex_s_list_of_models_says_what_each_takes() {
        let list =
            r#"{"models":[{"slug":"gpt-a","context_window":272000,"max_context_window":872000},{"slug":"gpt-b"}]}"#;
        let sizes = codex_sizes(list);
        assert_eq!((sizes.get("gpt-a"), sizes.get("gpt-b")), (Some(&272_000), None));
        assert!(codex_sizes("").is_empty() && codex_sizes("[]").is_empty());
    }

    #[test]
    fn a_grok_run_that_was_stopped_is_no_reply() {
        let reply = |out: &str| events_of(Kind::Grok, out, &Uses::default());
        assert_eq!(reply(r#"{"type":"result","result":"Hello.","is_error":false}"#).unwrap().text, "Hello.");
        assert!(reply(r#"{"type":"result","result":"I'll look it up.","is_error":true}"#).is_err());
        assert!(reply("permission required").is_err());
    }

    #[test]
    fn the_tools_each_cli_used_are_found_in_its_events() {
        let used = |kind, out: &str| {
            let uses = Uses::default();
            let reply = events_of(kind, out, &uses).unwrap().text;
            let uses = uses.lock().unwrap().clone();
            (reply, uses)
        };
        let one = |tool: &str, failed: Option<&str>| Used {
            server: "chess".into(),
            tool: tool.into(),
            failed: failed.map(String::from),
        };
        let claude = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"mcp__chess__list_games"},{"type":"tool_use","id":"b","name":"mcp__chess__get_board"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"none"},{"type":"tool_result","tool_use_id":"b","is_error":true,"content":[{"type":"text","text":"No game"}]}]}}"#,
            r#"{"type":"result","result":"Nothing on.","is_error":false}"#,
        ];
        let expected = vec![one("list_games", None), one("get_board", Some("No game"))];
        assert_eq!(used(Kind::Claude, &claude.join("\n")), ("Nothing on.".into(), expected.clone()));
        let codex = [
            r#"{"type":"item.completed","item":{"type":"mcp_tool_call","server":"chess","tool":"list_games","status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"type":"mcp_tool_call","server":"chess","tool":"get_board","status":"failed","error":null,"result":{"content":[{"type":"text","text":"No game"}]}}}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Nothing on."}}"#,
        ];
        assert_eq!(used(Kind::Codex, &codex.join("\n")), ("Nothing on.".into(), expected.clone()));
        let grok = [
            r#"{"type":"tool_call","subtype":"completed","tool_call":{"function":{"name":"search_tool","arguments":"{}","result":{"success":{}}}}}"#,
            r#"{"type":"tool_call","subtype":"completed","tool_call":{"function":{"name":"use_tool","arguments":"{\"tool_name\":\"chess__list_games\"}","result":{"success":{}}}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Let me look."}]}}"#,
            r#"{"type":"tool_call","subtype":"completed","tool_call":{"function":{"name":"use_tool","arguments":"{\"tool_name\":\"chess__get_board\"}","result":{"error":{"output":{"Error":"No game\n{\"error\":1}"}}}}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Nothing on."}]}}"#,
            r#"{"type":"result","result":"Let me look.Nothing on.","is_error":false}"#,
        ];
        assert_eq!(used(Kind::Grok, &grok.join("\n")), ("Nothing on.".into(), expected));
    }
}
