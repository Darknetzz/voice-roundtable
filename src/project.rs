//! A conversation's code projects, which its seats may read and never change: three tools
//! (`list`, `read`, `search`) kept inside the projects' folders by `resolve`. `api.rs` calls
//! them in this process; the CLIs reach them as an MCP server over stdio, the app's own exe run
//! with `--serve-project` (`serve_if_asked`). The same server lets them look things up in the
//! other conversations, where that is on (`history::Past`), with a project or without. Also lists Claude Code's sessions of a project's
//! folder, for the work handed to it (`handoff.rs`) to go on in.

use crate::history::Past;
use crate::memories::Known;
use crate::plugin::{dice, memories as remembering, web as surfing};
use crate::web::Asker;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};

/// What the MCP server and its tools are called: `project__read` and so on.
pub const SERVER: &str = "project";
/// The flag that makes the exe serve the tools instead of opening a window.
pub const FLAG: &str = "--serve-project";
/// Its own tools for the projects, as the models are offered them. The plugins that are on add
/// theirs (`tool_names`).
pub const TOOLS: [&str; 3] = ["list", "read", "search"];
/// Its tools for the other conversations.
pub const PAST_TOOLS: [&str; 2] = ["conversations_search", "conversations_read"];
/// What comes before each id of a plugin that is on, on the server's command line.
const PLUGIN_FLAG: &str = "--plugin";
/// What comes there before the conversations' folder, the current one's id (0 for none) and what
/// the user is called.
const PAST_FLAG: &str = "--conversations";
/// Before the memories' file and the agent whose private ones it may know, `-` for none.
const MEMORIES_FLAG: &str = "--memories";
/// Before the folder the app is asked for the web in, the conversation, the seat, and `search` or `-` without.
const WEB_FLAG: &str = "--web";
const DICE_FLAG: &str = "--dice";

const PROTOCOL: &str = "2025-06-18";
/// The most a tool's answer holds, in characters.
pub(crate) const MAX_CHARS: usize = 20_000;
const READ_LINES: usize = 400;
const MAX_READ_LINES: usize = 2_000;
const MAX_LISTED: usize = 400;
const MAX_FOUND: usize = 100;
/// Files bigger than this are not searched.
const MAX_SEARCHED_BYTES: u64 = 1_000_000;

/// A folder a conversation's seats may read, and the name they know it by.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub path: PathBuf,
    /// Who does the work handed off to this project.
    #[serde(default)]
    pub coder: Coder,
    /// The model the coder works with. Empty: the one your own settings for it name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// How much it thinks, as `backend::effort` takes it. Empty: as your own settings say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thinking: String,
    /// The coder's session the next hand-off goes on with, so it keeps what it did before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// What that session took up to now, where the coder counts a session and not a run (Codex).
    /// None when it is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent: Option<crate::turns::Usage>,
    /// The next hand-off starts a session of its own from `session`, leaving that one as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fork: bool,
    /// Whether work a seat hands off here runs without you pressing Run. None: as the conversation
    /// says (`Own::auto_run`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
    /// The commands seats may run here without you pressing Run, each letter for letter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// Whether seats may run any command here without you pressing Run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commands_auto: bool,
}

/// What a seat may look at, with the tools of this module: all of it only read.
#[derive(Clone, Default)]
pub struct Reach {
    /// The code projects.
    pub projects: Vec<Project>,
    /// The plugins that are on, whose tools are offered with the projects'.
    pub plugins: Vec<String>,
    /// The other conversations, where they are open to it.
    pub past: Option<Past>,
    /// The memories, as its agent knows them, where they are used.
    pub memories: Option<Known>,
    /// The way to the web, where it is open to it.
    pub web: Option<Asker>,
    /// The way to the app's dice, where it may roll them and have sums worked out.
    pub dice: Option<Asker>,
}

impl Reach {
    /// Nothing to look at, so no tools: the plugins' look at projects.
    pub fn is_empty(&self) -> bool {
        let looks = self.past.is_some() || self.memories.is_some() || self.web.is_some();
        self.projects.is_empty() && !looks && self.dice.is_none()
    }
}

/// The code agent work is handed to: a CLI that can change files.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Coder {
    #[default]
    Claude,
    Codex,
}

impl Coder {
    pub fn name(self) -> &'static str {
        match self {
            Coder::Claude => "Claude Code",
            Coder::Codex => "Codex",
        }
    }
}

impl Project {
    pub fn new(name: &str, path: &Path) -> Project {
        Project {
            name: name.into(),
            path: path.into(),
            coder: Coder::default(),
            model: String::new(),
            thinking: String::new(),
            session: None,
            spent: None,
            fork: false,
            auto: None,
            commands: Vec::new(),
            commands_auto: false,
        }
    }

    /// A project for this folder, named after it, with a number if `taken` has that name.
    pub fn of(path: &Path, taken: &[Project]) -> Project {
        let base: String = path
            .file_name()
            .map(|name| name.to_string_lossy().chars().filter(|c| !c.is_control() && *c != '/' && *c != '\\').collect())
            .filter(|name: &String| !name.trim().is_empty())
            .unwrap_or_else(|| "project".into());
        let free = |name: &str| !taken.iter().any(|p| p.name.eq_ignore_ascii_case(name));
        let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") }).find(|n| free(n));
        Project::new(&name.unwrap_or(base), path)
    }
}

/// A Claude Code session of a project's folder, for picking the one hand-offs go on in.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    /// The first thing asked in it, cut short.
    pub label: String,
    /// When it last changed, in Unix milliseconds.
    pub changed: u64,
}

/// How Claude Code names a folder's sessions folder: each character but a letter or digit is `-`.
fn mangled(path: &Path) -> String {
    let path = path.to_string_lossy();
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// The Claude Code sessions of a folder, newest first: read from `~/.claude/projects`, never
/// changed.
pub fn sessions(path: &Path) -> Vec<Session> {
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else { return Vec::new() };
    let name = mangled(path);
    let all = Path::new(&home).join(".claude").join("projects");
    let folder = std::fs::read_dir(&all)
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().eq_ignore_ascii_case(&name));
    let Some(folder) = folder else { return Vec::new() };
    let mut found: Vec<Session> = std::fs::read_dir(folder.path())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "jsonl"))
        .filter_map(|entry| {
            let id = entry.path().file_stem()?.to_string_lossy().into_owned();
            let changed = entry.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
            let file = std::io::BufReader::new(std::fs::File::open(entry.path()).ok()?);
            let label = file.lines().take(400).map_while(Result::ok).find_map(|line| asked(&line))?;
            Some(Session { id, label, changed: changed.as_millis() as u64 })
        })
        .collect();
    found.sort_by_key(|s| std::cmp::Reverse(s.changed));
    found.truncate(30);
    found
}

/// What was asked in a line of a session file, if it is a prompt typed in: not a tool's result,
/// a command or a reminder.
fn asked(line: &str) -> Option<String> {
    let line: Value = serde_json::from_str(line).ok()?;
    if line["type"] != "user" || line["isSidechain"] == true || line["isMeta"] == true {
        return None;
    }
    let text = line["message"]["content"].as_str()?.trim();
    if text.is_empty() || text.starts_with('<') {
        return None;
    }
    let short: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(70).collect();
    Some(if text.chars().count() > 70 { format!("{short}…") } else { short })
}

/// Files no seat may read, whatever `.gitignore` says: keys and the app's own secrets. The
/// workspace (`workspace.rs`) hides them from the user's file tree too.
pub(crate) fn denied(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == ".git"
        || lower.starts_with(".env")
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
        || [".pem", ".key", ".pfx", ".p12"].iter().any(|end| lower.ends_with(end))
        || ["connectors.toml", "providers.toml", ".npmrc", ".pypirc", ".netrc", "credentials.json"]
            .contains(&lower.as_str())
}

/// A walk of a folder that leaves out what git ignores and what is denied.
fn walk(dir: &Path) -> ignore::Walk {
    ignore::WalkBuilder::new(dir)
        .hidden(false)
        .require_git(false)
        .git_global(false)
        .filter_entry(|entry| !denied(&entry.file_name().to_string_lossy()))
        .build()
}

/// The `.gitignore` rules of each folder from a project's root down to one inside it.
pub(crate) struct Ignores(Vec<ignore::gitignore::Gitignore>);

impl Ignores {
    /// The rules that hold for what is in `dir`, a folder in `root` or `root` itself.
    pub(crate) fn of(root: &Path, dir: &Path) -> Ignores {
        let mut folder = root.to_path_buf();
        let mut folders = vec![folder.clone()];
        for part in dir.strip_prefix(root).into_iter().flat_map(Path::components) {
            folder.push(part);
            folders.push(folder.clone());
        }
        let rules = folders.iter().filter_map(|folder| {
            let file = folder.join(".gitignore");
            if !file.is_file() {
                return None;
            }
            let mut builder = ignore::gitignore::GitignoreBuilder::new(folder);
            builder.add(&file);
            builder.build().ok()
        });
        Ignores(rules.collect())
    }

    /// Whether git ignores `path`, or a folder it is in.
    pub(crate) fn hold(&self, path: &Path, is_dir: bool) -> bool {
        self.0.iter().any(|rules| rules.matched_path_or_any_parents(path, is_dir).is_ignore())
    }
}

/// Whether git ignores `path` in `root`, by the `.gitignore` of each folder from the root down.
pub(crate) fn ignored(root: &Path, path: &Path, is_dir: bool) -> bool {
    let Ok(inside) = path.strip_prefix(root) else { return true };
    Ignores::of(root, &root.join(inside.parent().unwrap_or(Path::new("")))).hold(path, is_dir)
}

/// The folder of a project and the file or folder `rest` names in it, both with links
/// followed: nothing outside the project or denied, by its own name or by what a link leads
/// to. `path` is what it is called when refused.
pub(crate) fn inside(project: &Project, rest: &str, path: &str) -> Result<(PathBuf, PathBuf)> {
    let mut inside = PathBuf::new();
    for part in Path::new(rest).components() {
        match part {
            Component::Normal(part) if denied(&part.to_string_lossy()) => bail!("{path} may not be read"),
            Component::Normal(part) => inside.push(part),
            Component::CurDir => {}
            _ => bail!("{path} is outside the project"),
        }
    }
    let root = project.path.canonicalize().with_context(|| format!("the project {} is gone", project.name))?;
    let full = root.join(&inside).canonicalize().map_err(|_| anyhow::anyhow!("there is no {path}"))?;
    // A link may lead out of the project, or to a file that is denied.
    let Ok(led) = full.strip_prefix(&root) else { bail!("{path} is outside the project") };
    anyhow::ensure!(
        !led.components().any(|part| denied(&part.as_os_str().to_string_lossy())),
        "{path} may not be read"
    );
    Ok((root, full))
}

/// The project and the file or folder a path names: its project's name, then a path inside it.
/// Nothing outside the project, ignored by git or denied is found.
fn resolve<'a>(projects: &'a [Project], path: &str) -> Result<(&'a Project, PathBuf, PathBuf)> {
    let path = path.trim().replace('\\', "/");
    let path = path.trim_matches('/');
    let (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let Some(project) = projects.iter().find(|p| p.name.eq_ignore_ascii_case(name)) else {
        let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
        bail!("no project {name:?}: paths start with one of {}", names.join(", "));
    };
    let (root, full) = inside(project, rest, path)?;
    anyhow::ensure!(!ignored(&root, &full, full.is_dir()), "{path} is ignored by git and may not be read");
    Ok((project, root, full))
}

/// How a file or folder is named to the models: its project's name, then its path in it.
pub(crate) fn shown(project: &Project, root: &Path, path: &Path) -> String {
    let inside = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    if inside.is_empty() { project.name.clone() } else { format!("{}/{inside}", project.name) }
}

pub(crate) fn cut(mut text: String) -> String {
    if text.chars().count() > MAX_CHARS {
        text = text.chars().take(MAX_CHARS).collect();
        text.push_str("\n… (cut short)");
    }
    text
}

/// The projects, or the files under a folder of one.
fn list(projects: &[Project], path: &str) -> Result<String> {
    if path.trim().trim_matches('/').is_empty() {
        let all: Vec<String> = projects.iter().map(|p| format!("{}/", p.name)).collect();
        return Ok(all.join("\n"));
    }
    let (project, root, dir) = resolve(projects, path)?;
    anyhow::ensure!(dir.is_dir(), "{path} is a file: read it");
    let mut out = Vec::new();
    for entry in walk(&dir).flatten().skip(1) {
        if out.len() == MAX_LISTED {
            out.push("… and more: list a folder further down".to_string());
            break;
        }
        let slash = if entry.file_type().is_some_and(|t| t.is_dir()) { "/" } else { "" };
        out.push(format!("{}{slash}", shown(project, &root, entry.path())));
    }
    Ok(cut(out.join("\n")))
}

/// Lines of a file, numbered from 1: `limit` of them from `offset`.
fn read(projects: &[Project], path: &str, offset: usize, limit: usize) -> Result<String> {
    let (_, _, file) = resolve(projects, path)?;
    anyhow::ensure!(file.is_file(), "{path} is a folder: list it");
    let bytes = std::fs::read(&file).with_context(|| format!("reading {path}"))?;
    anyhow::ensure!(!bytes.contains(&0), "{path} is not text");
    let text = String::from_utf8_lossy(&bytes);
    let (offset, limit) = (offset.max(1), limit.clamp(1, MAX_READ_LINES));
    let total = text.lines().count();
    let mut out: Vec<String> = text
        .lines()
        .enumerate()
        .skip(offset - 1)
        .take(limit)
        .map(|(n, line)| format!("{:>5}  {line}", n + 1))
        .collect();
    if offset - 1 + limit < total {
        out.push(format!("… {total} lines in all: read on from line {}", offset + limit));
    }
    Ok(cut(out.join("\n")))
}

/// Lines that hold `query`, case aside, in the files under a path (all projects for none).
/// The places a search goes through, each with its project and that one's folder: the one at
/// `path`, or every project when that is empty.
pub(crate) fn places<'a>(projects: &'a [Project], path: &str) -> Result<Vec<(&'a Project, PathBuf, PathBuf)>> {
    if !path.trim().trim_matches('/').is_empty() {
        return Ok(vec![resolve(projects, path)?]);
    }
    let root = |p: &Project| p.path.canonicalize().ok();
    Ok(projects.iter().filter_map(|p| root(p).map(|r| (p, r.clone(), r))).collect())
}

/// The text files in a folder that may be read, with what is in them; not those too large to search.
pub(crate) fn texts(place: &Path) -> impl Iterator<Item = (PathBuf, String)> {
    walk(place).flatten().filter_map(|entry| {
        if !entry.file_type().is_some_and(|t| t.is_file())
            || entry.metadata().is_ok_and(|m| m.len() > MAX_SEARCHED_BYTES)
        {
            return None;
        }
        let bytes = std::fs::read(entry.path()).ok()?;
        (!bytes.contains(&0)).then(|| (entry.into_path(), String::from_utf8_lossy(&bytes).into_owned()))
    })
}

fn search(projects: &[Project], query: &str, path: &str) -> Result<String> {
    let query = query.trim().to_lowercase();
    anyhow::ensure!(!query.is_empty(), "nothing to search for");
    let mut found = Vec::new();
    'all: for (project, root, place) in places(projects, path)? {
        for (file, text) in texts(&place) {
            for (n, line) in text.lines().enumerate() {
                if line.to_lowercase().contains(&query) {
                    if found.len() == MAX_FOUND {
                        found.push("… and more: search a folder further down".to_string());
                        break 'all;
                    }
                    let line: String = line.trim().chars().take(200).collect();
                    found.push(format!("{}:{}: {line}", shown(project, &root, &file), n + 1));
                }
            }
        }
    }
    Ok(if found.is_empty() { "Nothing found.".into() } else { cut(found.join("\n")) })
}

/// The name of every tool there is for this reach.
pub fn tool_names(reach: &Reach) -> Vec<String> {
    tools(reach).into_iter().map(|(name, ..)| name).collect()
}

/// Each tool's description and JSON Schema of its arguments: the projects' and those of the
/// plugins that are on (`plugin::tools`), which only read too, where there is a project, and the
/// conversations' where they are open.
pub fn tools(reach: &Reach) -> Vec<(String, &'static str, Value)> {
    let named = |(name, about, schema): (&str, _, _)| (name.to_string(), about, schema);
    let mut all = Vec::new();
    if !reach.projects.is_empty() {
        all.extend(own_tools().into_iter().map(named));
        all.extend(crate::plugin::tools(&reach.plugins));
    }
    if reach.past.is_some() {
        all.extend(past_tools().into_iter().map(named));
    }
    if reach.memories.is_some() {
        all.extend(crate::plugin::tools(&[remembering::ID.to_string()]));
    }
    if let Some(web) = &reach.web {
        let tools = crate::plugin::tools(&[surfing::ID.to_string()]);
        all.extend(tools.into_iter().filter(|(name, ..)| web.search || name != surfing::SEARCH));
    }
    if reach.dice.is_some() {
        all.extend(crate::plugin::tools(&[dice::ID.to_string()]));
    }
    all
}

fn past_tools() -> Vec<(&'static str, &'static str, Value)> {
    let [search, read] = PAST_TOOLS;
    vec![
        (
            search,
            "Finds earlier conversations that hold every word given, newest first: the id, day, title and people of \
             each, and where the words are.",
            json!({ "type": "object", "properties": {
                "query": { "type": "string", "description": "One or two words to look for; empty for the newest conversations" },
            } }),
        ),
        (
            read,
            "Reads what was said in an earlier conversation.",
            json!({ "type": "object", "required": ["id"], "properties": {
                "id": { "type": "integer", "description": "The conversation's id, from conversations_search" },
                "from": { "type": "integer", "description": "First message, from 1" },
            } }),
        ),
    ]
}

fn own_tools() -> Vec<(&'static str, &'static str, Value)> {
    let path = |what: &str| json!({ "type": "string", "description": what });
    vec![
        (
            "list",
            "Lists the projects, or the files under a folder of one. Paths start with the project's name.",
            json!({ "type": "object", "properties": { "path": path("Folder, such as myapp/src; empty for the projects") } }),
        ),
        (
            "read",
            "Reads a file of a project, its lines numbered.",
            json!({ "type": "object", "required": ["path"], "properties": {
                "path": path("File, such as myapp/src/main.rs"),
                "offset": { "type": "integer", "description": "First line, from 1" },
                "limit": { "type": "integer", "description": "How many lines, 400 if left out" },
            } }),
        ),
        (
            "search",
            "Finds the lines that hold some text, case aside, in a project's files.",
            json!({ "type": "object", "required": ["query"], "properties": {
                "query": { "type": "string", "description": "Text to look for" },
                "path": path("Folder or file to look in; empty for every project"),
            } }),
        ),
    ]
}

/// Run one of the tools offered for this reach. An error is the tool's answer, for the model
/// to read.
pub fn call(reach: &Reach, tool: &str, arguments: &Value) -> Result<String> {
    let text = |key: &str| arguments[key].as_str().unwrap_or("").to_string();
    let number = |key: &str, or: usize| arguments[key].as_u64().map_or(or, |n| n as usize);
    if let Some(past) = &reach.past {
        let [search, read] = PAST_TOOLS;
        if tool == search {
            return Ok(cut(past.search(&text("query"))));
        }
        if tool == read {
            // Some models send a long number as text.
            let id = arguments["id"].as_u64().or_else(|| text("id").trim().parse().ok());
            return past.read(id.context("id is the number conversations_search gave")?, number("from", 1));
        }
    }
    if let Some(known) = &reach.memories
        && tool == remembering::TOOL
    {
        return Ok(cut(known.search(&text("query"))?));
    }
    if let Some(web) = &reach.web
        && (tool == surfing::FETCH || web.search && tool == surfing::SEARCH)
    {
        // The app does it, and asks the user first.
        return web.call(tool.split_once('_').map_or(tool, |(_, tool)| tool), arguments);
    }
    if let Some(app) = &reach.dice {
        match tool {
            // The app rolls, and puts it down for everyone.
            dice::ROLL => return app.call(tool, arguments),
            dice::SUM => return crate::sums::work_out(&text("sum")).map_err(anyhow::Error::msg),
            _ => {}
        }
    }
    let projects = &reach.projects;
    anyhow::ensure!(!projects.is_empty(), "there is no tool {tool}");
    if let Some(done) = crate::plugin::call(projects, &reach.plugins, tool, arguments) {
        return done;
    }
    match tool {
        "list" => list(projects, &text("path")),
        "read" => read(projects, &text("path"), number("offset", 1), number("limit", READ_LINES)),
        "search" => search(projects, &text("query"), &text("path")),
        _ => bail!("there is no tool {tool}"),
    }
}

/// The command line that serves the tools for this reach: the exe running now, with `FLAG` and
/// what `parsed` reads.
pub fn command(reach: &Reach) -> Result<(PathBuf, Vec<String>)> {
    let exe = crate::backend::own_exe().context("finding the app's own exe")?;
    let mut args = vec![FLAG.to_string()];
    for plugin in &reach.plugins {
        args.extend([PLUGIN_FLAG.to_string(), plugin.clone()]);
    }
    if let Some(past) = &reach.past {
        let folder = past.folder.to_string_lossy().into_owned();
        args.extend([PAST_FLAG.to_string(), folder, past.current.unwrap_or(0).to_string(), past.me.clone()]);
    }
    if let Some(known) = &reach.memories {
        let agent = known.agent.clone().unwrap_or_else(|| "-".into());
        args.extend([MEMORIES_FLAG.to_string(), known.file.to_string_lossy().into_owned(), agent]);
    }
    if let Some(web) = &reach.web {
        let search = if web.search { "search" } else { "-" };
        let folder = web.folder.to_string_lossy().into_owned();
        args.extend([WEB_FLAG.to_string(), folder, web.key.to_string(), web.seat.clone(), search.to_string()]);
    }
    if let Some(app) = &reach.dice {
        let folder = app.folder.to_string_lossy().into_owned();
        args.extend([DICE_FLAG.to_string(), folder, app.key.to_string(), app.seat.clone()]);
    }
    for project in &reach.projects {
        args.push(project.name.clone());
        args.push(project.path.to_string_lossy().into_owned());
    }
    Ok((exe, args))
}

/// The reach a command line after `FLAG` gives: the plugins that are on, the conversations, the memories, the
/// web, the dice, then each project's name and folder. None if it cannot be read.
fn parsed(mut args: &[String]) -> Option<Reach> {
    let mut reach = Reach::default();
    while let [flag, plugin, more @ ..] = args
        && flag == PLUGIN_FLAG
    {
        reach.plugins.push(plugin.clone());
        args = more;
    }
    if let [flag, more @ ..] = args
        && flag == PAST_FLAG
    {
        let [folder, current, me, more @ ..] = more else { return None };
        // Without knowing which one the seat is in, none is served.
        let current: u64 = current.parse().ok()?;
        reach.past = Some(Past { folder: folder.into(), current: Some(current).filter(|id| *id != 0), me: me.clone() });
        args = more;
    }
    if let [flag, more @ ..] = args
        && flag == MEMORIES_FLAG
    {
        let [file, agent, more @ ..] = more else { return None };
        reach.memories = Some(Known { file: file.into(), agent: Some(agent.clone()).filter(|id| id != "-") });
        args = more;
    }
    if let [flag, more @ ..] = args
        && flag == WEB_FLAG
    {
        let [folder, key, seat, search, more @ ..] = more else { return None };
        let (folder, key, search) = (folder.into(), key.parse().ok()?, search == "search");
        reach.web = Some(Asker { folder, key, seat: seat.clone(), search });
        args = more;
    }
    if let [flag, more @ ..] = args
        && flag == DICE_FLAG
    {
        let [folder, key, seat, more @ ..] = more else { return None };
        reach.dice = Some(Asker { folder: folder.into(), key: key.parse().ok()?, seat: seat.clone(), search: false });
        args = more;
    }
    reach.projects = args.as_chunks::<2>().0.iter().map(|[name, path]| Project::new(name, Path::new(path))).collect();
    Some(reach)
}

/// If the exe was started with `FLAG`, serve the tools over stdio until stdin closes and say
/// so: the caller then exits. Otherwise false, and nothing happens.
pub fn serve_if_asked() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some(FLAG) {
        return false;
    }
    let Some(reach) = parsed(&args[1..]) else { return true };
    let (stdin, mut stdout) = (std::io::stdin().lock(), std::io::stdout().lock());
    for line in stdin.lines() {
        let Ok(line) = line else { break };
        let Ok(request) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(answer) = answer(&reach, &request)
            && writeln!(stdout, "{answer}").and_then(|()| stdout.flush()).is_err()
        {
            break;
        }
    }
    true
}

/// The server's answer to one message: none to a notification.
fn answer(reach: &Reach, request: &Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let result = match request["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": request["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "roundtable-project", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => {
            let tools: Vec<Value> = tools(reach)
                .into_iter()
                .map(|(name, description, schema)| json!({ "name": name, "description": description, "inputSchema": schema }))
                .collect();
            json!({ "tools": tools })
        }
        "tools/call" => {
            let params = &request["params"];
            let done = call(reach, params["name"].as_str().unwrap_or(""), &params["arguments"]);
            let (text, failed) = match done {
                Ok(text) => (text, false),
                Err(e) => (format!("{e:#}"), true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        method => {
            let error = json!({ "code": -32601, "message": format!("no method {method}") });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (PathBuf, Vec<Project>) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("roundtable-project-{}-{n}", std::process::id()));
        let root = base.join("app");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {\n    println!(\"Hello\");\n}\n").unwrap();
        std::fs::write(root.join(".gitignore"), "target/\nlocal.toml\n").unwrap();
        std::fs::write(root.join("target/out.txt"), "hello built").unwrap();
        std::fs::write(root.join("local.toml"), "hello = 1").unwrap();
        std::fs::write(root.join(".env"), "KEY=hello").unwrap();
        std::fs::write(base.join("outside.txt"), "hello outside").unwrap();
        (base, vec![Project::new("app", &root)])
    }

    #[test]
    fn files_are_listed_read_and_searched() {
        let (base, projects) = folder();
        assert_eq!(list(&projects, "").unwrap(), "app/");
        let listed = list(&projects, "app").unwrap();
        assert!(listed.contains("app/src/main.rs") && listed.contains("app/.gitignore"), "{listed}");
        assert!(!listed.contains("target") && !listed.contains("local.toml") && !listed.contains(".env"), "{listed}");
        assert_eq!(
            read(&projects, "app/src/main.rs", 2, 1).unwrap(),
            "    2      println!(\"Hello\");\n… 3 lines in all: read on from line 3"
        );
        let found = search(&projects, "HELLO", "").unwrap();
        assert_eq!(found, "app/src/main.rs:2: println!(\"Hello\");");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn nothing_outside_ignored_or_secret_is_read() {
        let (base, projects) = folder();
        for path in
            ["app/../outside.txt", "app/target/out.txt", "app/local.toml", "app/.env", "other/x", "/etc/passwd", "C:/x"]
        {
            assert!(read(&projects, path, 1, 10).is_err(), "{path}");
        }
        assert!(list(&projects, "app/target").is_err());
        assert!(search(&projects, "hello", "app/..").is_err());
        assert!(denied("server.PEM") && denied(".env.local") && denied("providers.toml") && !denied("main.rs"));
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Why `resolve` refuses a path.
    fn refused(projects: &[Project], path: &str) -> String {
        resolve(projects, path).map(|(_, _, full)| full).expect_err(path).to_string()
    }

    #[test]
    fn the_web_is_offered_with_or_without_a_project_and_says_who_asks() {
        let (base, projects) = folder();
        let asker = |search| Asker { folder: base.join("gone"), key: 5, seat: "Ada B".into(), search };
        for (search, names) in [(true, &[surfing::SEARCH, surfing::FETCH][..]), (false, &[surfing::FETCH])] {
            let alone = Reach { web: Some(asker(search)), ..Reach::default() };
            assert!(!alone.is_empty());
            assert_eq!(tool_names(&alone), names);
            for reach in [alone, Reach { web: Some(asker(search)), projects: projects.clone(), ..Reach::default() }] {
                let again = parsed(&command(&reach).unwrap().1[1..]).unwrap();
                assert_eq!((again.web, again.projects), (reach.web, reach.projects));
            }
        }
        let rolls = Reach { dice: Some(asker(false)), web: Some(asker(true)), ..Reach::default() };
        let again = parsed(&command(&rolls).unwrap().1[1..]).unwrap();
        assert_eq!((again.web, again.dice), (rolls.web, rolls.dice));
        let rolls = Reach { dice: Some(asker(false)), ..Reach::default() };
        assert_eq!(tool_names(&rolls), [dice::ROLL, dice::SUM]);
        assert_eq!(call(&rolls, dice::SUM, &json!({ "sum": "6 * 7" })).unwrap(), "42");
        assert!(call(&rolls, dice::ROLL, &json!({ "dice": "d6" })).is_err(), "nobody at the desk");
        assert!(!rolls.is_empty() && call(&Reach::default(), dice::SUM, &json!({ "sum": "1" })).is_err());
        let shut = Reach { web: Some(asker(false)), ..Reach::default() };
        for tool in [surfing::SEARCH, surfing::FETCH] {
            assert!(call(&shut, tool, &json!({})).is_err(), "no search, and nobody at the desk");
        }
        assert!(call(&Reach { projects, ..Reach::default() }, surfing::FETCH, &json!({})).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_path_inside_the_project_is_resolved() {
        let (base, projects) = folder();
        let root = base.join("app").canonicalize().unwrap();
        for path in ["app/src/main.rs", " APP\\src\\main.rs ", "/app/./src/main.rs"] {
            let (project, at, full) = resolve(&projects, path).unwrap();
            assert_eq!((project.name.as_str(), at, full), ("app", root.clone(), root.join("src/main.rs")), "{path}");
        }
        assert_eq!(resolve(&projects, "app").unwrap().2, root);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_path_outside_the_project_is_refused() {
        let (base, projects) = folder();
        // A folder beside it whose name starts the same is outside too.
        std::fs::create_dir_all(base.join("app-other")).unwrap();
        std::fs::write(base.join("app-other/x.txt"), "x").unwrap();
        for path in ["app/../outside.txt", "app/src/../../outside.txt", "app\\..\\app-other\\x.txt", "app/.."] {
            assert!(refused(&projects, path).ends_with("is outside the project"), "{path}");
        }
        assert!(refused(&projects, "app-other/x.txt").starts_with("no project"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ignored_and_denied_files_are_refused() {
        let (base, projects) = folder();
        let root = base.join("app");
        std::fs::write(root.join("src/.gitignore"), "made.rs\n").unwrap();
        std::fs::write(root.join("src/made.rs"), "").unwrap();
        for path in ["app/local.toml", "app/target", "app/target/out.txt", "app/src/made.rs"] {
            assert!(refused(&projects, path).contains("ignored by git"), "{path}");
        }
        // Denied by name, also in a folder, in other letters and without any `.gitignore`.
        std::fs::remove_file(root.join(".gitignore")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        for file in [".git/config", "src/server.PEM", "src/providers.toml", "src/ID_RSA"] {
            std::fs::write(root.join(file), "secret").unwrap();
        }
        for path in ["app/.env", "app/.git/config", "app/src/server.PEM", "app/src/providers.toml", "app/src/ID_RSA"] {
            assert!(refused(&projects, path).ends_with("may not be read"), "{path}");
        }
        assert!(resolve(&projects, "app/local.toml").is_ok(), "only git's rules held it back");
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A link to a folder. On Windows a junction, which any account may make.
    fn link(to: &Path, at: &Path) {
        #[cfg(windows)]
        {
            let made =
                crate::backend::quiet(Path::new("cmd")).args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap();
            assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        }
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(to, at).unwrap();
    }

    #[test]
    fn a_link_is_followed_only_to_what_may_be_read() {
        let (base, projects) = folder();
        let root = base.join("app");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/config"), "secret").unwrap();
        let links = [("out", base.clone()), ("built", root.join("target")), ("repo", root.join(".git"))];
        for (name, to) in &links {
            link(to, &root.join(name));
        }
        link(&root.join("src"), &root.join("code"));
        assert!(refused(&projects, "app/out").ends_with("is outside the project"));
        assert!(refused(&projects, "app/out/outside.txt").ends_with("is outside the project"));
        assert!(refused(&projects, "app/built/out.txt").contains("ignored by git"));
        assert!(refused(&projects, "app/repo/config").ends_with("may not be read"));
        let full = resolve(&projects, "app/code/main.rs").unwrap().2;
        assert_eq!(full, root.canonicalize().unwrap().join("src/main.rs"));
        // The links go first, so that no removal follows one.
        for name in ["out", "built", "repo", "code"] {
            let at = root.join(name);
            std::fs::remove_dir(&at).or_else(|_| std::fs::remove_file(&at)).unwrap();
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn claude_codes_sessions_are_found_by_folder_and_first_question() {
        assert_eq!(mangled(Path::new(r"D:\Kriss\Git\voice-roundtable")), "D--Kriss-Git-voice-roundtable");
        assert_eq!(mangled(Path::new(r"\\?\C:\Program Files (x86)\x")), "C--Program-Files--x86--x");
        let typed = r#"{"type":"user","isSidechain":false,"message":{"role":"user","content":"Can we  talk?"}}"#;
        assert_eq!(asked(typed).as_deref(), Some("Can we talk?"));
        let reminder = r#"{"type":"user","message":{"content":"<command-name>/clear</command-name>"}}"#;
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"x"}]}}"#;
        assert!(asked(reminder).is_none() && asked(result).is_none() && asked("{}").is_none());
    }

    #[test]
    fn a_project_is_named_after_its_folder() {
        let one = Project::of(Path::new("D:/Git/app"), &[]);
        assert_eq!(one.name, "app");
        assert_eq!(Project::of(Path::new("E:/other/App"), &[one]).name, "App 2");
    }

    #[test]
    fn the_conversations_are_offered_without_a_project_and_only_where_they_are_open() {
        let (base, projects) = folder();
        let kept = base.join("conversations");
        std::fs::create_dir_all(&kept).unwrap();
        for id in [1, 2] {
            let one = json!({ "id": id, "title": "Boats", "lines": [{ "speaker": "Human", "text": "Boats float." }] });
            std::fs::write(kept.join(format!("{id}.json")), one.to_string()).unwrap();
        }
        let past = Some(Past { folder: kept, current: Some(2), me: "Ada".into() });
        let plugins = vec!["git".to_string()];
        let alone = Reach { projects: Vec::new(), plugins: plugins.clone(), past: past.clone(), ..Reach::default() };
        assert_eq!(tool_names(&alone), PAST_TOOLS);
        assert!(!alone.is_empty() && Reach { past: None, ..alone.clone() }.is_empty());
        let shut = Reach { projects: projects.clone(), plugins: plugins.clone(), ..Reach::default() };
        assert!(tool_names(&shut).iter().all(|name| !name.starts_with("conversations")));

        let found = call(&alone, "conversations_search", &json!({ "query": "float" })).unwrap();
        assert!(found.starts_with("1 · ") && !found.contains("\n2 · "), "{found}");
        for id in [json!(1), json!("1")] {
            assert!(
                call(&alone, "conversations_read", &json!({ "id": id })).unwrap().contains("**Ada:** Boats float.")
            );
        }
        assert!(call(&alone, "conversations_read", &json!({ "id": 2 })).is_err(), "the one the seat is in");
        assert!(call(&alone, "conversations_read", &json!({ "id": "../1" })).is_err(), "no path");
        assert!(call(&alone, "read", &json!({ "path": "app/src/main.rs" })).is_err(), "no project");
        assert!(call(&alone, "git_status", &json!({})).is_err(), "no project");
        assert!(call(&shut, "conversations_read", &json!({ "id": 1 })).is_err());

        // What goes on the command line comes back from it.
        for reach in [alone, shut, Reach { projects, plugins, past, memories: None, web: None, dice: None }] {
            let again = parsed(&command(&reach).unwrap().1[1..]).unwrap();
            assert_eq!((again.projects, again.plugins), (reach.projects, reach.plugins));
            assert_eq!(again.past, reach.past);
        }
        assert!(parsed(&["--conversations".into(), "x".into(), "y".into(), "z".into()]).is_none());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_seat_searches_the_memories_as_its_agent_alone() {
        use crate::memories::{self, New, Owner};
        let (base, projects) = folder();
        for whose in ["ada", "bo", ""] {
            let owner = (!whose.is_empty()).then(|| Owner { id: whose.into(), name: whose.into() });
            memories::add(&base, New { text: format!("Told by {whose}!"), owner, ..New::default() }).unwrap();
        }
        let of = |agent: &str| Reach { memories: Some(Known::of(&base, agent)), ..Reach::default() };
        assert_eq!(tool_names(&of("ada")), [remembering::TOOL]);
        // Over the command line as in the app, with a project or without, for a seat with an agent or none.
        for (agent, knows) in [("ada", vec!["ada"]), ("bo", vec!["bo"]), ("", vec![])] {
            for reach in [of(agent), Reach { projects: projects.clone(), ..of(agent) }] {
                let served = parsed(&command(&reach).unwrap().1[1..]).unwrap();
                assert_eq!((&served.memories, served.projects.len()), (&reach.memories, reach.projects.len()));
                for reach in [&reach, &served] {
                    // What it says of who is asking changes nothing.
                    let asked = json!({ "query": "told", "agent": "bo", "owner": "bo" });
                    let found = call(reach, remembering::TOOL, &asked).unwrap();
                    assert!(found.contains("Told by !"), "{found}");
                    for whose in ["ada", "bo"] {
                        assert_eq!(found.contains(whose), knows.contains(&whose), "{agent}: {found}");
                    }
                }
            }
        }
        assert!(call(&Reach { projects, ..Reach::default() }, remembering::TOOL, &json!({})).is_err());
        // Nothing of what is kept is in an error.
        std::fs::write(base.join(memories::FILE), "[\"Told by bo\"").unwrap();
        let why = call(&of("ada"), remembering::TOOL, &json!({})).unwrap_err().to_string();
        assert!(!why.contains("Told"), "{why}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_server_answers_as_mcp() {
        let (base, projects) = folder();
        let reach = Reach { projects, ..Reach::default() };
        let ask = |method: &str, params: Value| {
            answer(&reach, &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        };
        assert_eq!(
            ask("initialize", json!({ "protocolVersion": "2025-03-26" })).unwrap()["result"]["protocolVersion"],
            "2025-03-26"
        );
        assert_eq!(ask("tools/list", json!({})).unwrap()["result"]["tools"][1]["name"], "read");
        let read = ask("tools/call", json!({ "name": "read", "arguments": { "path": "app/.env" } })).unwrap();
        assert_eq!(read["result"]["isError"], true);
        assert!(answer(&reach, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
        assert!(ask("resources/list", json!({})).unwrap()["error"].is_object());
        let with_git = Reach { plugins: vec!["git".into()], ..reach.clone() };
        let with_git = answer(&with_git, &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        assert_eq!(with_git.unwrap()["result"]["tools"][3]["name"], "git_status");
        std::fs::remove_dir_all(base).unwrap();
    }
}
