//! A backup: the parts of the app picked under Import/Export, in one zip file. Conversations go
//! under `conversations/`, the settings picked in `roundtable.toml`, and the servers and
//! connectors in their own files, without their keys unless those were asked for. The app's
//! scenarios go under `scenarios/`, one folder each.

use crate::attach;
use crate::config::{self, Config, Connectors, Providers};
use crate::history::{self, Format, Imported};
use crate::memories;
use crate::scenario;
use crate::turns;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// What goes into a backup, or is taken from one.
#[derive(Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Parts {
    pub conversations: bool,
    pub presets: bool,
    pub snippets: bool,
    /// The seats in the settings: what new seats start as.
    pub agents: bool,
    /// Every other setting.
    pub settings: bool,
    pub servers: bool,
    pub connectors: bool,
    /// The app's own scenarios.
    pub scenarios: bool,
    /// What seats remember across conversations.
    pub memories: bool,
    /// Keys and header values of the servers and connectors.
    pub keys: bool,
}

impl Parts {
    /// Conversations alone: exported as they always were, not as a backup.
    pub fn conversations_only(&self) -> bool {
        !(self.presets
            || self.snippets
            || self.agents
            || self.settings
            || self.servers
            || self.connectors
            || self.scenarios
            || self.memories)
    }
}

/// An export of every conversation, or of everything picked: what it is called and how it is
/// written. With more than conversations picked it is one backup, and so always a zip.
pub struct Export {
    parts: Parts,
    format: Format,
    zip: bool,
}

impl Export {
    pub fn new(parts: Parts, format: Format, zip: bool) -> Export {
        Export { parts, format, zip: zip || !parts.conversations_only() }
    }

    /// One zip file, not a folder with a file for each conversation.
    pub fn zipped(&self) -> bool {
        self.zip
    }

    /// The name of its file, or of its folder.
    pub fn name(&self) -> String {
        let what = if self.parts.conversations_only() { "conversations" } else { "backup" };
        let ext = if self.zip { ".zip" } else { "" };
        format!("Roundtable {what} {}{ext}", history::today())
    }

    /// Where it goes in `dir` when nobody is asked: a name not taken yet. A folder is made.
    pub fn place(&self, dir: &Path) -> Result<PathBuf> {
        let to = attach::untaken(dir, &self.name());
        if !self.zip {
            std::fs::create_dir(&to)?;
        }
        Ok(to)
    }

    /// Write it to `to`. `dir` is the conversations folder, `me` what the user is called.
    pub fn write(&self, config: &Config, dir: &Path, to: &Path, me: &str) -> Result<usize> {
        match (self.parts.conversations_only(), self.zip) {
            (false, _) => write(config, dir, to, self.parts, self.format, me),
            (true, true) => history::export_zip(dir, to, self.format, me),
            (true, false) => history::export_all(dir, to, self.format, me),
        }
    }
}

/// What picked files hold, for the page to offer.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Held {
    pub conversations: usize,
    pub presets: usize,
    pub snippets: usize,
    pub agents: usize,
    pub settings: bool,
    pub servers: usize,
    pub connectors: usize,
    pub scenarios: usize,
    pub memories: usize,
}

const SETTINGS: &str = "roundtable.toml";
const SERVERS: &str = "providers.toml";
const CONNECTORS: &str = "connectors.toml";
const SCENARIOS: &str = "scenarios/";

/// Keys of `roundtable.toml` that are a part of their own. `mic` and `sound` are where the
/// switches were left, and `phone` opens this computer to phones: not settings to carry over.
fn part_of(key: &str, parts: Parts) -> bool {
    match key {
        "seat" => parts.agents,
        "preset" => parts.presets,
        "snippet" => parts.snippets,
        "mic" | "sound" | "phone" => false,
        _ => parts.settings,
    }
}

/// The settings picked, as a `roundtable.toml` of their own. None when none are.
fn settings_text(config: &Config, parts: Parts) -> Result<Option<String>> {
    let mut table = toml::Table::try_from(config)?;
    table.retain(|key, _| part_of(key, parts));
    Ok((!table.is_empty()).then(|| toml::to_string(&table)).transpose()?)
}

/// A file of the settings folder, without its keys unless `keys`. None if there is no file.
fn secret_file(base: &Path, name: &str, keys: bool) -> Result<Option<String>> {
    let file = base.join(name);
    if !file.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&file).with_context(|| format!("reading {name}"))?;
    Ok(Some(if keys { text } else { config::redact(&text).with_context(|| format!("in {name}"))? }))
}

/// Write the parts picked into one zip file. `dir` is the conversations folder, `me` what the
/// user is called. Returns how many files it holds.
pub fn write(config: &Config, dir: &Path, to: &Path, parts: Parts, format: Format, me: &str) -> Result<usize> {
    let mut files: Vec<(String, String)> = Vec::new();
    if parts.conversations {
        let each = history::export_files(dir, format, me)?;
        files.extend(each.into_iter().map(|(name, text)| (format!("conversations/{name}"), text)));
    }
    if let Some(text) = settings_text(config, parts)? {
        files.push((SETTINGS.into(), text));
    }
    if parts.scenarios {
        let each = scenario::export(&config.path("scenarios".as_ref()));
        files.extend(each.into_iter().map(|(path, text)| (format!("{SCENARIOS}{path}"), text)));
    }
    let memories = config.base.join(memories::FILE);
    if parts.memories && memories.is_file() {
        files.push((memories::FILE.into(), std::fs::read_to_string(&memories)?));
    }
    for (wanted, name) in [(parts.servers, SERVERS), (parts.connectors, CONNECTORS)] {
        if let Some(text) = wanted.then(|| secret_file(&config.base, name, parts.keys)).transpose()?.flatten() {
            files.push((name.into(), text));
        }
    }
    let out = std::fs::File::create(to).with_context(|| format!("writing {}", to.display()))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(out));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in &files {
        zip.start_file(name.as_str(), options)?;
        zip.write_all(text.as_bytes())?;
    }
    // Attached files, with conversations kept as they are: a transcript has no lines to show them.
    let attached = if parts.conversations && format == Format::Json { history::attachments(dir) } else { Vec::new() };
    for (name, path) in &attached {
        zip.start_file(format!("conversations/{name}"), options)?;
        zip.write_all(&std::fs::read(path)?)?;
    }
    zip.finish().with_context(|| format!("writing {}", to.display()))?;
    Ok(files.len())
}

/// The settings files of a backup, by name, from the zip files among `paths`. A second zip's
/// file of the same name is taken too, after the first.
fn settings_files(paths: &[PathBuf]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for path in paths.iter().filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))) {
        let Ok(mut zip) =
            std::fs::File::open(path).map_err(anyhow::Error::from).and_then(|f| Ok(zip::ZipArchive::new(f)?))
        else {
            continue;
        };
        for name in [SETTINGS, SERVERS, CONNECTORS, memories::FILE] {
            let Ok(mut entry) = zip.by_name(name) else { continue };
            let mut text = String::new();
            if entry.read_to_string(&mut text).is_ok() {
                found.push((name.to_string(), text));
            }
        }
    }
    found
}

/// The scenarios' files of the zip files among `paths`, as (`<id>/<path>`, text).
fn scenario_files(paths: &[PathBuf]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for path in paths.iter().filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))) {
        let Ok(mut zip) =
            std::fs::File::open(path).map_err(anyhow::Error::from).and_then(|f| Ok(zip::ZipArchive::new(f)?))
        else {
            continue;
        };
        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else { continue };
            let Some(inside) = entry.name().ok().and_then(|name| name.strip_prefix(SCENARIOS).map(str::to_string))
            else {
                continue;
            };
            let mut text = String::new();
            if entry.size() <= 64 * 1024 && entry.read_to_string(&mut text).is_ok() {
                found.push((inside, text));
            }
        }
    }
    found
}

/// How many scenarios those files hold.
fn scenarios_in(files: &[(String, String)]) -> usize {
    let mut ids: Vec<&str> = files.iter().filter_map(|(path, _)| path.split_once('/').map(|(id, _)| id)).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len()
}

/// How many conversations the files hold: `.json` files, and those inside zip files.
fn conversations_in(paths: &[PathBuf]) -> usize {
    let json = |name: &str| name.to_lowercase().ends_with(".json");
    let mut count = 0;
    for path in paths {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
            count += usize::from(json(&path.to_string_lossy()));
            continue;
        }
        let Ok(zip) = std::fs::File::open(path).map_err(anyhow::Error::from).and_then(|f| Ok(zip::ZipArchive::new(f)?))
        else {
            continue;
        };
        count += zip.file_names().filter(|name| name.as_ref().is_ok_and(|name| json(name))).count();
    }
    count
}

/// What the picked files hold.
pub fn peek(paths: &[PathBuf]) -> Held {
    let mut held = Held {
        conversations: conversations_in(paths),
        scenarios: scenarios_in(&scenario_files(paths)),
        ..Held::default()
    };
    for (name, text) in settings_files(paths) {
        match name.as_str() {
            SETTINGS => {
                let Ok(table) = text.parse::<toml::Table>() else { continue };
                let len = |key| table.get(key).and_then(toml::Value::as_array).map_or(0, Vec::len);
                held.presets += len("preset");
                held.snippets += len("snippet");
                held.agents += len("seat");
                held.settings |= table.keys().any(|key| !own_part(key));
            }
            SERVERS => held.servers += config::tables_in(&text),
            memories::FILE => held.memories += memories::held(&text),
            _ => held.connectors += config::tables_in(&text),
        }
    }
    held
}

/// What an import did.
#[derive(Default)]
pub struct Taken {
    pub conversations: Imported,
    pub presets: usize,
    pub snippets: usize,
    pub agents: usize,
    pub settings: bool,
    pub servers: usize,
    pub connectors: usize,
    pub scenarios: usize,
    pub memories: usize,
    /// Presets, snippets, agents, servers, connectors and scenarios that were here already, by name, and
    /// memories that were.
    pub there: usize,
    /// The settings as they now are, when they changed.
    pub config: Option<Config>,
}

/// "1 preset", "2 presets".
fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

impl Taken {
    /// One short line for the window: "Imported 3 conversations, 1 server. 2 were already here."
    pub fn line(&self) -> String {
        let mut got: Vec<String> = [
            (self.conversations.added, "conversation"),
            (self.presets, "preset"),
            (self.snippets, "snippet"),
            (self.agents, "agent"),
            (self.servers, "server"),
            (self.connectors, "connector"),
            (self.scenarios, "scenario"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, one)| count(n, one))
        .collect();
        match self.memories {
            0 => {}
            1 => got.push("1 memory".into()),
            n => got.push(format!("{n} memories")),
        }
        if self.settings {
            got.push("the settings".into());
        }
        let mut line =
            if got.is_empty() { "Nothing new imported.".to_string() } else { format!("Imported {}.", got.join(", ")) };
        match self.there + self.conversations.skipped {
            0 => {}
            1 => line += " 1 was already here.",
            n => line += &format!(" {n} were already here."),
        }
        match self.conversations.failed {
            0 => {}
            1 => line += " 1 file could not be read.",
            n => line += &format!(" {n} files could not be read."),
        }
        line
    }
}

/// Keys of `roundtable.toml` that are lists of their own, not "other settings".
fn own_part(key: &str) -> bool {
    matches!(key, "preset" | "snippet" | "seat")
}

/// Add to `here` those of `read` whose name it does not have yet; counts what came and what was there.
fn add_named<T>(here: &mut Vec<T>, read: Vec<T>, name: impl Fn(&T) -> String, taken: &mut usize, there: &mut usize) {
    for item in read {
        if here.iter().any(|old| name(old) == name(&item)) {
            *there += 1;
        } else {
            here.push(item);
            *taken += 1;
        }
    }
}

/// `current` with the picked parts of a backup's `roundtable.toml` taken in: presets, snippets and
/// agents whose name is not here yet, and with `settings` every other setting.
fn merged(current: &Config, text: &str, parts: Parts, taken: &mut Taken) -> Result<Config> {
    let raw: toml::Table = text.parse().map_err(|_| anyhow::anyhow!("the settings in the backup cannot be read"))?;
    let read = Config::parse(text).context("the settings in the backup")?;
    let mut new = current.clone();
    if parts.settings && raw.keys().any(|key| !own_part(key)) {
        new = Config {
            seats: current.seats.clone(),
            presets: current.presets.clone(),
            snippets: current.snippets.clone(),
            mic: current.mic,
            sound: current.sound,
            phone: current.phone.clone(),
            // Whether code agents run unasked is for this computer to say.
            handoff_auto: current.handoff_auto,
            // And what seats may open on the web.
            web: current.web.clone(),
            base: current.base.clone(),
            ..read.clone()
        };
        // Whether phones may connect, and seats have the web, is for this computer to say.
        for id in ["phone", "web", "commands"] {
            new.plugins.insert(id.into(), current.plugins.get(id).copied().unwrap_or(false));
        }
        taken.settings = true;
    }
    if parts.presets && raw.contains_key("preset") {
        let name = |preset: &config::Preset| preset.name.trim().to_lowercase();
        add_named(&mut new.presets, read.presets, name, &mut taken.presets, &mut taken.there);
    }
    if parts.snippets && raw.contains_key("snippet") {
        let name = |snippet: &config::Snippet| snippet.name.trim().to_lowercase();
        add_named(&mut new.snippets, read.snippets, name, &mut taken.snippets, &mut taken.there);
    }
    if parts.agents && raw.contains_key("seat") {
        let name = |seat: &config::Seat| turns::tag(&seat.name);
        add_named(&mut new.seats, read.seats, name, &mut taken.agents, &mut taken.there);
    }
    Ok(new)
}

/// Take the picked parts of the files into the app: conversations into `dir`, servers and
/// connectors into their files beside the settings, and the settings into `Taken::config`,
/// for the engine to put into effect. Nothing here is overwritten by a namesake.
pub fn take(current: &Config, dir: &Path, paths: &[PathBuf], parts: Parts) -> Result<Taken> {
    take_from(current, dir, paths, parts, settings_files(paths))
}

/// `take` for the engine on a phone, where a key is never in a file: those in the backup are left out, as
/// are agents of the CLIs, which only a computer has.
pub fn take_own(current: &Config, dir: &Path, path: &Path, parts: Parts) -> Result<Taken> {
    let paths = [path.to_path_buf()];
    let mut files = settings_files(&paths);
    for (name, text) in &mut files {
        if [SERVERS, CONNECTORS].contains(&name.as_str()) {
            *text = config::redact(text).with_context(|| format!("in the {name} of the backup"))?;
        }
    }
    let mut taken = take_from(current, dir, &paths, parts, files)?;
    without_clis(&mut taken);
    Ok(taken)
}

/// Agents of the CLIs are of no use on a phone.
fn without_clis(taken: &mut Taken) {
    if let Some(config) = &mut taken.config {
        let all = config.seats.len();
        config.seats.retain(|seat| !config::Agent::SEATED.contains(&seat.agent));
        taken.agents = taken.agents.saturating_sub(all - config.seats.len());
    }
}

/// The servers and agents of a computer, for the engine on one of the user's phones.
// No Debug: it may hold keys.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Setup {
    /// A `providers.toml` with no key in it.
    pub servers: String,
    /// A `roundtable.toml` with agents alone. Empty when there are none.
    pub agents: String,
    /// How many agents stay behind, since they run a CLI.
    pub left: usize,
    /// What the names in `servers` stand for, where the user let the phone have that.
    #[serde(skip_serializing_if = "config::Secrets::is_empty")]
    pub secrets: config::Secrets,
}

/// What a phone may take over from this computer: with `keys`, the servers' keys and header values too.
pub fn hand_over(config: &Config, keys: bool) -> Result<Setup> {
    let mut config = config.clone();
    let all = config.seats.len();
    config.seats.retain(|seat| !config::Agent::SEATED.contains(&seat.agent));
    let agents = if config.seats.is_empty() {
        String::new()
    } else {
        settings_text(&config, Parts { agents: true, ..Parts::default() })?.unwrap_or_default()
    };
    let (servers, mut secrets) = Providers::handed(&config.base, &config.seats)?;
    if !keys {
        secrets.clear();
    }
    Ok(Setup { servers, agents, left: all - config.seats.len(), secrets })
}

/// Add what a computer handed over that is not here, and give the servers that are the keys they lack. `host` is where
/// this phone reaches that computer. Returns how many got one, too.
pub fn take_over(current: &Config, setup: &Setup, host: &str) -> Result<(Taken, usize)> {
    let servers = config::redact(&config::seen_from_afar(&setup.servers, host)?)?;
    let parts = Parts { agents: true, servers: true, ..Parts::default() };
    // The agents first: if they cannot be read, nothing is written.
    let files = vec![(SETTINGS.to_string(), setup.agents.clone()), (SERVERS.to_string(), servers.clone())];
    let mut taken = take_from(current, Path::new(""), &[], parts, files)?;
    without_clis(&mut taken);
    Ok((taken, Providers::fill(&current.base, &servers)?))
}

fn take_from(
    current: &Config,
    dir: &Path,
    paths: &[PathBuf],
    parts: Parts,
    files: Vec<(String, String)>,
) -> Result<Taken> {
    let mut taken = Taken::default();
    if parts.conversations {
        taken.conversations = history::import(dir, paths)?;
    }
    if parts.scenarios {
        let (added, there) = scenario::adopt(&current.path("scenarios".as_ref()), scenario_files(paths));
        (taken.scenarios, taken.there) = (added, taken.there + there);
    }
    let mut config = current.clone();
    for (name, text) in &files {
        match name.as_str() {
            SETTINGS if parts.presets || parts.snippets || parts.agents || parts.settings => {
                config = merged(&config, text, parts, &mut taken)?;
            }
            SERVERS if parts.servers => {
                let (added, there) = Providers::add(&current.base, text)?;
                (taken.servers, taken.there) = (taken.servers + added, taken.there + there);
            }
            CONNECTORS if parts.connectors => {
                let (added, there) = Connectors::add(&current.base, text)?;
                (taken.connectors, taken.there) = (taken.connectors + added, taken.there + there);
            }
            _ => {}
        }
    }
    // After the agents that came along, which some of them may belong to.
    for (_, text) in files.iter().filter(|(name, _)| parts.memories && name == memories::FILE) {
        let (added, there) = memories::adopt(&mut config, text)?;
        (taken.memories, taken.there) = (taken.memories + added, taken.there + there);
    }
    if config != *current {
        taken.config = Some(config);
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_is_named_and_placed() {
        let dir = std::env::temp_dir().join(format!("roundtable-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let talks = Parts { conversations: true, ..Parts::default() };
        let today = history::today();
        let folder = Export::new(talks, Format::Json, false);
        assert_eq!((folder.zipped(), folder.name()), (false, format!("Roundtable conversations {today}")));
        assert_eq!(folder.place(&dir).unwrap(), dir.join(folder.name()));
        let second = folder.place(&dir).unwrap();
        assert_eq!(second, dir.join(format!("{} (2)", folder.name())));
        assert!(second.is_dir());
        let zip = Export::new(talks, Format::Json, true);
        assert_eq!((zip.zipped(), zip.name()), (true, format!("Roundtable conversations {today}.zip")));
        // A backup is a zip, asked for or not, and its file is not made ahead.
        let backup = Export::new(Parts { settings: true, ..talks }, Format::Json, false);
        assert_eq!((backup.zipped(), backup.name()), (true, format!("Roundtable backup {today}.zip")));
        assert!(!backup.place(&dir).unwrap().exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("roundtable-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SERVERS_TEXT: &str = "# mine\n[local]\nurl = \"http://localhost:1234/v1\"\nkey = \"sk-secret\"\n\n\
        [gemini]\nurl = \"https://example.com/v1\"\nkey = \"${GEMINI_KEY}\"\nheaders = { X-Org = \"org-secret\" }\n";
    const LINKS_TEXT: &str = "[notes]\nurl = \"https://example.com/mcp\"\ntools = [\"search\"]\n\
        headers = { Authorization = \"Bearer shared\" }\n\n[notes.claude]\nAuthorization = \"Bearer own\"\n\
        X-From = \"${MY_TOKEN}\"\n";

    #[test]
    fn redacting_blanks_keys_and_headers_but_keeps_variables_and_comments() {
        let servers = config::redact(SERVERS_TEXT).unwrap();
        assert!(!servers.contains("sk-secret") && !servers.contains("org-secret"), "{servers}");
        assert!(servers.contains("${GEMINI_KEY}") && servers.contains("# mine"), "{servers}");
        assert!(servers.contains("http://localhost:1234/v1"));
        let links = config::redact(LINKS_TEXT).unwrap();
        assert!(!links.contains("shared") && !links.contains("own"), "{links}");
        assert!(links.contains("${MY_TOKEN}") && links.contains("search"), "{links}");
    }

    #[test]
    fn headers_imported_without_keys_say_they_have_no_value() {
        let base = folder("unset");
        std::fs::write(base.join(SERVERS), config::redact(SERVERS_TEXT).unwrap()).unwrap();
        std::fs::write(base.join(CONNECTORS), config::redact(LINKS_TEXT).unwrap()).unwrap();
        let servers = Providers::load(&base).unwrap().servers();
        assert!(servers.iter().all(|server| server.headers.iter().all(|header| !header.set)));
        let link = &Connectors::load(&base).unwrap().links()[0];
        assert!(!link.headers[0].set);
        let own: Vec<(&str, bool)> = link.seats[0].headers.iter().map(|h| (h.name.as_str(), h.set)).collect();
        assert_eq!(own, [("Authorization", false), ("X-From", true)]);
    }

    #[test]
    fn tables_are_added_by_name_and_namesakes_kept() {
        let base = folder("tables");
        std::fs::write(base.join(SERVERS), "[Local]\nurl = \"http://here/v1\"\n").unwrap();
        let (added, there) = Providers::add(&base, SERVERS_TEXT).unwrap();
        assert_eq!((added, there), (1, 1));
        let now = std::fs::read_to_string(base.join(SERVERS)).unwrap();
        assert!(now.contains("http://here/v1") && now.contains("[gemini]"), "{now}");
        assert!(!now.contains("localhost:1234"), "{now}");
        // Into no file at all, and a connector with a seat's table comes whole.
        assert_eq!(Connectors::add(&base, LINKS_TEXT).unwrap(), (1, 0));
        let links = Connectors::load(&base).unwrap().links();
        assert_eq!(links[0].seats.len(), 1);
        // A file that would not load is refused and nothing is written.
        assert!(Providers::add(&base, "[bad]\nnope = 1\n").is_err());
        assert!(!std::fs::read_to_string(base.join(SERVERS)).unwrap().contains("bad"));
    }

    #[test]
    fn a_backup_does_not_say_whether_phones_may_connect() {
        let parts = Parts { settings: true, ..Parts::default() };
        for on in [true, false] {
            let mut current = Config::default();
            current.plugins.insert("phone".into(), on);
            for text in [format!("[plugins]\nphone = {}\ntodos = true", !on), "[phone]\nenabled = true".into()] {
                let new = merged(&current, &text, parts, &mut Taken::default()).unwrap();
                assert_eq!(new.plugins["phone"], on, "{text}");
                assert_eq!(new.plugins["todos"], text.contains("todos"));
            }
        }
    }

    #[test]
    fn a_backup_does_not_open_the_web() {
        let parts = Parts { settings: true, ..Parts::default() };
        let text =
            "handoff_timeout_mins = 45\n[plugins]\nweb = true\ncommands = true\n[web]\nask = false\nsites = [\"*.no\"]";
        let new = merged(&Config::default(), text, parts, &mut Taken::default()).unwrap();
        assert_eq!((new.plugins["web"], new.web, new.handoff_timeout_mins), (false, config::Web::default(), 45));
        assert!(!new.plugins["commands"]);
    }

    #[test]
    fn a_backup_does_not_have_work_run_by_itself() {
        let parts = Parts { settings: true, ..Parts::default() };
        let text = "handoff_auto = true\nhandoff_timeout_mins = 45";
        let new = merged(&Config::default(), text, parts, &mut Taken::default()).unwrap();
        assert_eq!((new.handoff_auto, new.handoff_timeout_mins), (false, 45));
    }

    #[test]
    fn a_backup_holds_what_was_picked_and_brings_it_back() {
        let from = folder("from");
        let dir = from.join("conversations");
        std::fs::create_dir_all(&dir).unwrap();
        let id = history::now();
        let conversation = format!("{{\"id\":{id},\"title\":\"Hi\",\"lines\":[]}}");
        assert_eq!(history::import(&dir, &[write_file(&from, "one.json", &conversation)]).unwrap().added, 1);
        std::fs::write(from.join(SERVERS), SERVERS_TEXT).unwrap();
        std::fs::write(from.join(CONNECTORS), LINKS_TEXT).unwrap();
        let mut config = Config { base: from.clone(), reply_cap: 9, ..Config::default() };
        config.presets.push(config::Preset { name: "Mine".into(), text: "Be kind.".into(), ..Default::default() });
        config.snippets.push(config::Snippet { name: "Hi".into(), text: "Say hi.".into(), ..Default::default() });
        config.seats[0].name = "Claudia".into();

        let zip = from.join("backup.zip");
        let all = Parts {
            conversations: true,
            presets: true,
            snippets: true,
            agents: true,
            servers: true,
            connectors: true,
            ..Parts::default()
        };
        assert_eq!(write(&config, &dir, &zip, all, Format::Json, "Ada").unwrap(), 4);
        let held = peek(std::slice::from_ref(&zip));
        assert_eq!(
            held,
            Held {
                conversations: 1,
                presets: 15,
                snippets: 6,
                agents: 3,
                settings: false,
                servers: 2,
                connectors: 1,
                ..Held::default()
            }
        );

        // Into a fresh app: what is new comes in, namesakes stay as they are.
        let to = folder("to");
        let here = Config { base: to.clone(), ..Config::default() };
        let picked = Parts {
            conversations: true,
            presets: true,
            snippets: true,
            agents: true,
            servers: true,
            ..Parts::default()
        };
        let taken = take(&here, &to.join("conversations"), std::slice::from_ref(&zip), picked).unwrap();
        assert_eq!(taken.conversations.added, 1);
        assert_eq!((taken.presets, taken.agents, taken.servers, taken.connectors), (1, 1, 2, 0));
        assert!(!taken.settings);
        let new = taken.config.as_ref().unwrap();
        assert_eq!(new.reply_cap, here.reply_cap);
        assert!(new.presets.iter().any(|p| p.name == "Mine"));
        assert!(new.snippets.iter().any(|s| s.name == "Hi"));
        assert_eq!(new.seats.len(), 4);
        assert!(!to.join(CONNECTORS).exists());
        assert!(!std::fs::read_to_string(to.join(SERVERS)).unwrap().contains("sk-secret"));
        assert_eq!(
            taken.line(),
            "Imported 1 conversation, 1 preset, 1 snippet, 1 agent, 2 servers. 21 were already here."
        );
    }

    #[test]
    fn presets_of_an_older_backup_come_in_with_their_kind() {
        let old = "[[preset]]\nname = \"Snake\"\ntext = \"Lie.\"\ntags = [\"personality\"]\n";
        let parts = Parts { presets: true, ..Parts::default() };
        let new = merged(&Config::default(), old, parts, &mut Taken::default()).unwrap();
        let snake = new.presets.last().unwrap();
        assert_eq!((snake.name.as_str(), snake.kind), ("Snake", config::PresetKind::Personality));
        assert!(snake.tags.is_empty());
    }

    #[test]
    fn scenarios_go_into_a_backup_and_come_back_once() {
        let from = folder("scenes-from");
        let kept = scenario::Scenario {
            title: "Night Shift".into(),
            characters: vec![("Ada".into(), "You work nights.".into())],
            ..scenario::Scenario::default()
        };
        scenario::add(&from.join("scenarios"), &kept).unwrap();
        let config = Config { base: from.clone(), ..Config::default() };
        let zip = from.join("backup.zip");
        let parts = Parts { scenarios: true, ..Parts::default() };
        assert!(!parts.conversations_only());
        write(&config, &from.join("conversations"), &zip, parts, Format::Json, "Ada").unwrap();
        assert_eq!(peek(std::slice::from_ref(&zip)).scenarios, 1);
        let to = folder("scenes-to");
        let here = Config { base: to.clone(), ..Config::default() };
        let taken = take(&here, &to.join("conversations"), std::slice::from_ref(&zip), parts).unwrap();
        assert_eq!(taken.line(), "Imported 1 scenario.");
        assert_eq!(scenario::load(&to.join("scenarios"), "Night-Shift").unwrap(), kept);
        let again = take(&here, &to.join("conversations"), std::slice::from_ref(&zip), parts).unwrap();
        assert_eq!(again.line(), "Nothing new imported. 1 was already here.");
        std::fs::remove_dir_all(from).unwrap();
        std::fs::remove_dir_all(to).unwrap();
    }

    #[test]
    fn memories_go_into_a_backup_and_find_their_agent() {
        let (from, to) = (folder("memories-from"), folder("memories-to"));
        let ada = config::Seat { name: "Ada".into(), id: "a1".into(), ..config::Seat::default() };
        let config = Config { base: from.clone(), seats: vec![ada], ..Config::default() };
        let owner = Some(memories::Owner { id: "a1".into(), name: "Ada".into() });
        for (text, owner) in [("Kim sings", None), ("Kim owns a boat", owner)] {
            memories::add(&from, memories::New { text: text.into(), owner, ..Default::default() }).unwrap();
        }
        let zip = from.join("backup.zip");
        let parts = Parts { memories: true, agents: true, ..Parts::default() };
        assert!(!Parts { memories: true, ..Parts::default() }.conversations_only());
        write(&config, &from, &zip, parts, Format::Json, "Kim").unwrap();
        assert_eq!(peek(std::slice::from_ref(&zip)).memories, 2);
        let here = Config { base: to.clone(), ..Config::default() };
        let without = take(&here, &to, std::slice::from_ref(&zip), Parts { agents: true, ..Parts::default() }).unwrap();
        assert!(without.memories == 0 && !to.join(memories::FILE).exists());
        let taken = take(&here, &to, std::slice::from_ref(&zip), parts).unwrap();
        assert_eq!(taken.line(), "Imported 1 agent, 2 memories.");
        let ada = taken.config.unwrap().seats.pop().unwrap();
        assert!(memories::Known::of(&to, &ada.id).search("boat").unwrap().contains("Kim"));
        assert!(!memories::Known::of(&to, "").search("boat").unwrap().contains("Kim"));
        std::fs::remove_dir_all(from).unwrap();
        std::fs::remove_dir_all(to).unwrap();
    }

    #[test]
    fn other_settings_are_taken_whole_but_not_the_switches() {
        let from = folder("settings");
        let config = Config { base: from.clone(), reply_cap: 9, mic: false, ..Config::default() };
        let zip = from.join("backup.zip");
        let parts = Parts { settings: true, ..Parts::default() };
        write(&config, &from, &zip, parts, Format::Json, "Ada").unwrap();
        assert_eq!(peek(std::slice::from_ref(&zip)), Held { settings: true, ..Held::default() });
        let mut here = Config { base: from.clone(), ..Config::default() };
        here.seats.truncate(1);
        let taken = take(&here, &from, std::slice::from_ref(&zip), parts).unwrap();
        let new = taken.config.as_ref().unwrap();
        assert_eq!((new.reply_cap, new.mic, new.seats.len()), (9, true, 1));
        assert_eq!(taken.line(), "Imported the settings.");
    }

    #[test]
    fn keys_go_in_only_when_asked() {
        let from = folder("keys");
        std::fs::write(from.join(SERVERS), SERVERS_TEXT).unwrap();
        let config = Config { base: from.clone(), ..Config::default() };
        let zip = from.join("backup.zip");
        let read = |zip: &Path| {
            let mut archive = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
            let mut text = String::new();
            archive.by_name(SERVERS).unwrap().read_to_string(&mut text).unwrap();
            text
        };
        write(&config, &from, &zip, Parts { servers: true, ..Parts::default() }, Format::Json, "Ada").unwrap();
        assert!(!read(&zip).contains("sk-secret"));
        write(&config, &from, &zip, Parts { servers: true, keys: true, ..Parts::default() }, Format::Json, "Ada")
            .unwrap();
        assert!(read(&zip).contains("sk-secret"));
    }

    fn write_file(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}
