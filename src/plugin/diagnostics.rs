//! Diagnostics: the problems a project's compiler and linters find (cargo check or clippy, tsc,
//! eslint, ruff). Running one runs the project's own code (build scripts, macros, configs), so
//! only the user starts a check; seats read what the last one found, from a file in the temp
//! folder, since their tools may run in the `--serve-project` process.

use super::Plugin;
use super::git::{checked, cut, named};
use crate::backend;
use crate::config::Config;
use crate::project::{self, Project};
use crate::workspace::{self, Actor, Op};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The most a seat's tool answer holds, in characters, as in `project.rs`.
const MAX_CHARS: usize = 20_000;
/// The most problems kept from one check.
const MAX_PROBLEMS: usize = 2_000;
/// How many problems `full` shows the whole compiler message of.
const FULL_COUNT: usize = 10;
/// A checker still running after this is stopped.
const TIMEOUT: Duration = Duration::from_secs(5 * 60);

pub struct Diagnostics;

impl Plugin for Diagnostics {
    fn id(&self) -> &'static str {
        "diagnostics"
    }

    fn name(&self) -> &'static str {
        "Diagnostics"
    }

    fn about(&self) -> &'static str {
        "Runs cargo check or clippy, tsc, eslint and ruff on save or when asked, and marks the problems in the tree and the editor. Seats may read what the last check found."
    }

    fn icon(&self) -> &'static str {
        "lucide/stethoscope"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["core"]
    }

    fn since(&self) -> &'static str {
        "0.7.0"
    }

    fn needs(&self) -> &'static str {
        "cargo, tsc, eslint or ruff, for the projects that use them"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Checks a project when one of its files is saved, or when you press Check.",
            "A Problems tab beside Files lists the errors and warnings of each project.",
            "Files with problems are marked in the tree, and the problems are underlined in the editor.",
            "A check runs the project's own code, such as build scripts, so only you can start one.",
            "Seats can read what the last check found.",
        ]
    }

    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        vec![(
            "list",
            "Lists the errors and warnings the user's last check found in the projects (compiler and linters). It does not run a check.",
            json!({ "type": "object", "properties": {
                "path": { "type": "string", "description": "Project, file or folder, such as myapp or myapp/src; empty for every project" },
                "errors_only": { "type": "boolean", "description": "Leave out warnings and notes" },
                "full": { "type": "boolean", "description": "Add the whole compiler message for the first few" },
            } }),
        )]
    }

    fn call(&self, projects: &[Project], tool: &str, arguments: &Value) -> Result<String> {
        if tool != "list" {
            bail!("there is no tool {tool}");
        }
        let path = arguments["path"].as_str().unwrap_or("").trim();
        let errors_only = arguments["errors_only"].as_bool().unwrap_or(false);
        let full = arguments["full"].as_bool().unwrap_or(false);
        let picked: Vec<(&Project, String)> = if path.is_empty() {
            projects.iter().map(|p| (p, String::new())).collect()
        } else {
            vec![named(projects, path)?]
        };
        let now = now();
        let told: Vec<String> = picked
            .into_iter()
            .map(|(project, within)| match cached(project) {
                Some(report) => told(project, &report, &within, errors_only, full, now),
                None => format!("{}: not checked yet; the user starts checks", project.name),
            })
            .collect();
        Ok(cut(told.join("\n\n"), MAX_CHARS))
    }

    fn command(&self, config: &Config, projects: &[Project], name: &str, arguments: Value) -> Result<Value> {
        let project =
            projects.get(arguments["project"].as_u64().unwrap_or(u64::MAX) as usize).context("that project is gone")?;
        Ok(match name {
            "check" => {
                workspace::allowed(Actor::User, Op::Check)?;
                json!(check(config, project)?)
            }
            "report" => {
                workspace::allowed(Actor::User, Op::Read)?;
                json!(cached(project))
            }
            _ => bail!("there is no command {name}"),
        })
    }
}

/// What one check of a project found.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// When it ran, in seconds since 1970.
    pub at: u64,
    pub ran: Vec<Ran>,
    pub problems: Vec<Problem>,
}

/// A checker of a check, and what went wrong running it, if anything did.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Ran {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// A problem at a place in a file, the path inside the project. Lines and columns count from 1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Problem {
    pub path: String,
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub severity: Severity,
    /// What said it: cargo, clippy, tsc, eslint or ruff.
    pub source: String,
    #[serde(default)]
    pub code: String,
    pub message: String,
    /// The compiler's whole message, where it gives one (cargo).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rendered: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    fn word(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "note",
        }
    }
}

/// The checkers there are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Checker {
    Cargo,
    Tsc,
    Eslint,
    Ruff,
}

impl Checker {
    const ALL: [Checker; 4] = [Checker::Cargo, Checker::Tsc, Checker::Eslint, Checker::Ruff];

    fn on(self, config: &Config) -> bool {
        let d = &config.diagnostics;
        match self {
            Checker::Cargo => d.cargo,
            Checker::Tsc => d.tsc,
            Checker::Eslint => d.eslint,
            Checker::Ruff => d.ruff,
        }
    }

    /// Whether the project's folder is one this checks.
    fn fits(self, root: &Path) -> bool {
        let has = |name: &str| root.join(name).is_file();
        match self {
            Checker::Cargo => has("Cargo.toml"),
            Checker::Tsc => has("tsconfig.json"),
            Checker::Eslint => {
                ["eslint.config.js", "eslint.config.mjs", "eslint.config.cjs", "eslint.config.ts"]
                    .iter()
                    .any(|n| has(n))
                    || [
                        ".eslintrc",
                        ".eslintrc.js",
                        ".eslintrc.cjs",
                        ".eslintrc.json",
                        ".eslintrc.yml",
                        ".eslintrc.yaml",
                    ]
                    .iter()
                    .any(|n| has(n))
            }
            Checker::Ruff => {
                has("ruff.toml")
                    || has(".ruff.toml")
                    || std::fs::read_to_string(root.join("pyproject.toml")).is_ok_and(|t| t.contains("[tool.ruff"))
            }
        }
    }

    /// The program it runs: the project's own for tsc and eslint, from `node_modules`.
    fn exe(self, root: &Path) -> Result<PathBuf> {
        let local = |name: &str| {
            let exe = root.join("node_modules").join(".bin").join(format!("{name}.cmd"));
            exe.is_file().then_some(exe).with_context(|| format!("{name} is not installed in node_modules"))
        };
        match self {
            Checker::Cargo => {
                backend::find("cargo.exe").or_else(|| backend::find("cargo")).context("cargo is not on PATH")
            }
            Checker::Tsc => local("tsc"),
            Checker::Eslint => local("eslint"),
            Checker::Ruff => backend::find("ruff.exe").or_else(|| backend::find("ruff")).context("ruff is not on PATH"),
        }
    }

    fn name(self, config: &Config) -> &'static str {
        match self {
            Checker::Cargo if config.diagnostics.clippy => "clippy",
            Checker::Cargo => "cargo",
            Checker::Tsc => "tsc",
            Checker::Eslint => "eslint",
            Checker::Ruff => "ruff",
        }
    }

    fn args(self, config: &Config) -> Vec<&'static str> {
        match self {
            Checker::Cargo => vec![
                if config.diagnostics.clippy { "clippy" } else { "check" },
                "--message-format=json",
                "--all-targets",
                "--quiet",
            ],
            Checker::Tsc => vec!["--noEmit", "--pretty", "false"],
            Checker::Eslint => vec!["-f", "json", "."],
            Checker::Ruff => vec!["check", "--output-format", "json", "--exit-zero", "--no-cache", "."],
        }
    }
}

/// The projects a check is running in, by folder: one at a time each.
static RUNNING: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Check a project with each checker that is on and fits it, and keep what they found.
fn check(config: &Config, project: &Project) -> Result<Report> {
    let root = project.path.canonicalize().with_context(|| format!("the project {} is gone", project.name))?;
    {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if !running.get_or_insert_default().insert(root.clone()) {
            bail!("a check is already running in {}", project.name);
        }
    }
    let report = checks(config, &root);
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().remove(&root);
    keep(&root, &report);
    Ok(report)
}

/// What each checker that is on and fits the folder finds, or why it could not run.
fn checks(config: &Config, root: &Path) -> Report {
    let mut report = Report { at: now(), ..Report::default() };
    for checker in Checker::ALL.into_iter().filter(|c| c.on(config) && c.fits(root)) {
        let name = checker.name(config);
        match run(checker, config, root) {
            Ok(found) => {
                report.problems.extend(found);
                report.ran.push(Ran { name: name.into(), failed: None });
            }
            Err(e) => report.ran.push(Ran { name: name.into(), failed: Some(format!("{e:#}")) }),
        }
    }
    report.problems.sort_by(|a, b| (a.severity, &a.path, a.line, a.col).cmp(&(b.severity, &b.path, b.line, b.col)));
    report.problems.dedup();
    report.problems.truncate(MAX_PROBLEMS);
    report
}

/// Run one checker in the project's folder and read what it found.
fn run(checker: Checker, config: &Config, root: &Path) -> Result<Vec<Problem>> {
    let exe = checker.exe(root)?;
    let mut command = backend::quiet(&exe);
    for name in backend::withheld() {
        command.env_remove(name);
    }
    command
        .current_dir(workspace::plain(root))
        .args(checker.args(config))
        .env("CARGO_TERM_COLOR", "never")
        .env("NO_COLOR", "1")
        .env("FORCE_COLOR", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().with_context(|| format!("starting {}", exe.display()))?;
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("stopped after {} minutes", TIMEOUT.as_secs() / 60);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    let source = checker.name(config);
    let found = match checker {
        Checker::Cargo => cargo(&out, &workspace_root(&exe, root).unwrap_or_else(|| root.to_path_buf()), root, source),
        Checker::Tsc => tsc(&out, root),
        Checker::Eslint => eslint(&out, root),
        Checker::Ruff => ruff(&out, root),
    };
    // A checker that failed and found nothing said why on stderr (a config error, say).
    if !status.success() && found.is_empty() {
        let said = if err.trim().is_empty() { out.trim() } else { err.trim() };
        let said: String = said.lines().take(6).collect::<Vec<_>>().join("\n");
        bail!("{}", cut(if said.is_empty() { format!("exited with {status}") } else { said }, 600));
    }
    Ok(found)
}

/// The folder of the cargo workspace a project is in: span paths are relative to it.
fn workspace_root(cargo: &Path, root: &Path) -> Option<PathBuf> {
    let mut command = backend::quiet(cargo);
    for name in backend::withheld() {
        command.env_remove(name);
    }
    let out = command
        .current_dir(workspace::plain(root))
        .args(["locate-project", "--workspace", "--message-format", "plain"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let manifest = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    out.status.success().then(|| manifest.parent().map(Path::to_path_buf)).flatten()
}

/// A path a checker named, from `base` if relative, as a path inside the project at `root`:
/// None for one outside it, gone, or denied.
fn local(root: &Path, base: &Path, file: &str) -> Option<String> {
    let full = base.join(file).canonicalize().ok()?;
    let inside = full.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for part in inside.components() {
        let Component::Normal(part) = part else { return None };
        let part = part.to_string_lossy();
        if project::denied(&part) {
            return None;
        }
        parts.push(part.into_owned());
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Problems from `cargo check --message-format=json`: each `compiler-message` at its primary span.
fn cargo(out: &str, base: &Path, root: &Path, source: &str) -> Vec<Problem> {
    out.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event["reason"] == "compiler-message")
        .filter_map(|event| {
            let message = &event["message"];
            let span = message["spans"].as_array()?.iter().find(|s| s["is_primary"] == true)?;
            let severity = match message["level"].as_str()? {
                "error" | "error: internal compiler error" => Severity::Error,
                "warning" => Severity::Warning,
                _ => Severity::Info,
            };
            let at = |key: &str| span[key].as_u64().unwrap_or(1).max(1) as u32;
            Some(Problem {
                path: local(root, base, span["file_name"].as_str()?)?,
                line: at("line_start"),
                col: at("column_start"),
                end_line: at("line_end"),
                end_col: at("column_end"),
                severity,
                source: source.into(),
                code: message["code"]["code"].as_str().unwrap_or("").into(),
                message: message["message"].as_str().unwrap_or("").into(),
                rendered: message["rendered"].as_str().unwrap_or("").trim_end().into(),
            })
        })
        .collect()
}

/// Problems from `tsc --pretty false`: `file(line,col): error TS1234: what`, and lines indented
/// under it that go on with the message.
fn tsc(out: &str, root: &Path) -> Vec<Problem> {
    let mut found: Vec<Problem> = Vec::new();
    let mut last_kept = false;
    for line in out.lines() {
        if line.starts_with(' ') {
            if last_kept && let Some(last) = found.last_mut() {
                last.message.push('\n');
                last.message.push_str(line.trim());
            }
            continue;
        }
        last_kept = false;
        let Some((place, rest)) = line.split_once("): ") else { continue };
        let Some((file, at)) = place.rsplit_once('(') else { continue };
        let Some((row, col)) = at.split_once(',') else { continue };
        let (Ok(row), Ok(col)) = (row.parse::<u32>(), col.parse::<u32>()) else { continue };
        let Some((kind, message)) = rest.split_once(": ") else { continue };
        let (severity, code) = kind.split_once(' ').unwrap_or((kind, ""));
        let severity = match severity {
            "error" => Severity::Error,
            "warning" => Severity::Warning,
            _ => Severity::Info,
        };
        let Some(path) = local(root, root, file) else { continue };
        found.push(Problem {
            path,
            line: row.max(1),
            col: col.max(1),
            end_line: row.max(1),
            end_col: col.max(1),
            severity,
            source: "tsc".into(),
            code: code.into(),
            message: message.into(),
            rendered: String::new(),
        });
        last_kept = true;
    }
    found
}

/// Problems from `eslint -f json`: files, each with its messages.
fn eslint(out: &str, root: &Path) -> Vec<Problem> {
    let Ok(Value::Array(files)) = serde_json::from_str::<Value>(out.trim()) else { return Vec::new() };
    files
        .iter()
        .filter_map(|file| Some((local(root, root, file["filePath"].as_str()?)?, file["messages"].as_array()?)))
        .flat_map(|(path, messages)| {
            messages.iter().map(move |m| {
                let at = |key: &str, or: u32| m[key].as_u64().map_or(or, |n| n.max(1) as u32);
                let (line, col) = (at("line", 1), at("column", 1));
                Problem {
                    path: path.clone(),
                    line,
                    col,
                    end_line: at("endLine", line),
                    end_col: at("endColumn", col),
                    severity: if m["severity"] == 2 { Severity::Error } else { Severity::Warning },
                    source: "eslint".into(),
                    code: m["ruleId"].as_str().unwrap_or("").into(),
                    message: m["message"].as_str().unwrap_or("").into(),
                    rendered: String::new(),
                }
            })
        })
        .collect()
}

/// Problems from `ruff check --output-format json`. One without a rule is a syntax error.
fn ruff(out: &str, root: &Path) -> Vec<Problem> {
    let Ok(Value::Array(found)) = serde_json::from_str::<Value>(out.trim()) else { return Vec::new() };
    found
        .iter()
        .filter_map(|m| {
            let at = |place: &str, key: &str| m[place][key].as_u64().unwrap_or(1).max(1) as u32;
            let code = m["code"].as_str().unwrap_or("");
            Some(Problem {
                path: local(root, root, m["filename"].as_str()?)?,
                line: at("location", "row"),
                col: at("location", "column"),
                end_line: at("end_location", "row"),
                end_col: at("end_location", "column"),
                severity: if code.is_empty() { Severity::Error } else { Severity::Warning },
                source: "ruff".into(),
                code: code.into(),
                message: m["message"].as_str().unwrap_or("").into(),
                rendered: String::new(),
            })
        })
        .collect()
}

/// A report as a seat reads it: a line per problem under `within`, newest-first notes when a
/// file changed after the check.
fn told(project: &Project, report: &Report, within: &str, errors_only: bool, full: bool, now: u64) -> String {
    let under = |path: &str| within.is_empty() || path == within || path.starts_with(&format!("{within}/"));
    let shown: Vec<&Problem> =
        report.problems.iter().filter(|p| under(&p.path) && (!errors_only || p.severity == Severity::Error)).collect();
    let errors = shown.iter().filter(|p| p.severity == Severity::Error).count();
    let ran: Vec<String> = report
        .ran
        .iter()
        .map(|r| match &r.failed {
            Some(why) => format!("{} (failed: {})", r.name, why.lines().next().unwrap_or("")),
            None => r.name.clone(),
        })
        .collect();
    let ran = if ran.is_empty() { "no checker fits it".to_string() } else { ran.join(", ") };
    let mut lines = vec![format!(
        "{}: checked {} by {ran}; {errors} errors, {} other",
        project.name,
        ago(now.saturating_sub(report.at)),
        shown.len() - errors
    )];
    let changed = |path: &str| {
        let Ok(meta) = std::fs::metadata(project.path.join(path)) else { return false };
        meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() > report.at)
    };
    let mut seen_changed = HashSet::new();
    for (i, p) in shown.iter().enumerate() {
        let code = if p.code.is_empty() { String::new() } else { format!(" [{}]", p.code) };
        let stale = if seen_changed.contains(&p.path) || changed(&p.path) {
            seen_changed.insert(p.path.clone());
            " (file changed since)"
        } else {
            ""
        };
        let first = p.message.lines().next().unwrap_or("");
        lines.push(format!(
            "{}/{}:{}:{} {}{code}: {first}{stale}",
            project.name,
            p.path,
            p.line,
            p.col,
            p.severity.word()
        ));
        if full && i < FULL_COUNT && !p.rendered.is_empty() {
            lines.push(p.rendered.clone());
        }
    }
    lines.join("\n")
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} minutes ago", seconds / 60),
        3600..86400 => format!("{} hours ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86400),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Where a project's last report is kept: the temp folder, named after its folder.
fn kept_at(root: &Path) -> PathBuf {
    // FNV-1a: the same in every build, unlike `DefaultHasher`.
    let name = root.to_string_lossy().to_lowercase();
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    std::env::temp_dir().join("roundtable-diagnostics").join(format!("{hash:016x}.json"))
}

fn keep(root: &Path, report: &Report) {
    let file = kept_at(root);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string(report) {
        let _ = std::fs::write(file, text);
    }
}

/// The last report of a project, if it was checked.
fn cached(project: &Project) -> Option<Report> {
    let root = project.path.canonicalize().ok()?;
    let text = std::fs::read_to_string(kept_at(&root)).ok()?;
    let mut report: Report = serde_json::from_str(&text).ok()?;
    // What a report names passes the checks a seat's path does, whoever wrote the file.
    report.problems.retain(|p| checked(&p.path).is_ok_and(|c| c == p.path && !c.is_empty()));
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rt-diag-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("src/a.ts"), "let a: number = 'x';\n").unwrap();
        std::fs::write(dir.join("app.py"), "import os\n").unwrap();
        std::fs::write(dir.join(".env"), "KEY=1\n").unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn cargo_messages_are_read_at_their_primary_span() {
        let root = folder("cargo");
        let out = [
            json!({ "reason": "compiler-artifact" }),
            json!({ "reason": "compiler-message", "message": {
                "level": "error", "message": "mismatched types", "code": { "code": "E0308" },
                "rendered": "error[E0308]: mismatched types\n", "spans": [
                    { "file_name": "src/main.rs", "is_primary": false, "line_start": 9, "line_end": 9, "column_start": 1, "column_end": 2 },
                    { "file_name": "src/main.rs", "is_primary": true, "line_start": 1, "line_end": 1, "column_start": 4, "column_end": 8 },
                ] } }),
            json!({ "reason": "compiler-message", "message": { "level": "warning", "message": "aborting", "spans": [] } }),
            json!({ "reason": "compiler-message", "message": { "level": "warning", "message": "secret", "spans": [
                { "file_name": ".env", "is_primary": true, "line_start": 1, "line_end": 1, "column_start": 1, "column_end": 1 },
            ] } }),
            json!({ "reason": "compiler-message", "message": { "level": "warning", "message": "elsewhere", "spans": [
                { "file_name": "../../outside.rs", "is_primary": true, "line_start": 1, "line_end": 1, "column_start": 1, "column_end": 1 },
            ] } }),
        ]
        .map(|v| v.to_string())
        .join("\n");
        let found = cargo(&out, &root, &root, "cargo");
        assert_eq!(found.len(), 1, "{found:?}");
        let p = &found[0];
        assert_eq!((p.path.as_str(), p.line, p.col, p.end_col), ("src/main.rs", 1, 4, 8));
        assert_eq!((p.severity, p.code.as_str()), (Severity::Error, "E0308"));
        assert_eq!(p.rendered, "error[E0308]: mismatched types");
    }

    #[test]
    fn cargo_paths_are_taken_from_the_workspace_above_a_project() {
        let base = folder("workspace");
        let root = base.join("src");
        let out = json!({ "reason": "compiler-message", "message": { "level": "warning", "message": "unused", "spans": [
            { "file_name": "src/main.rs", "is_primary": true, "line_start": 1, "line_end": 1, "column_start": 1, "column_end": 3 },
        ] } });
        let found = cargo(&out.to_string(), &base, &root, "clippy");
        assert_eq!(found[0].path, "main.rs");
        assert_eq!(found[0].source, "clippy");
    }

    #[test]
    fn tsc_lines_and_their_continuations_are_read() {
        let root = folder("tsc");
        let out = "src/a.ts(1,5): error TS2322: Type 'string' is not assignable to type 'number'.\n  Something more.\nerror TS5023: Unknown compiler option.\nmissing.ts(2,1): error TS1: gone\n";
        let found = tsc(out, &root);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].path.as_str(), found[0].line, found[0].col), ("src/a.ts", 1, 5));
        assert_eq!(found[0].code, "TS2322");
        assert!(found[0].message.ends_with("\nSomething more."));
    }

    #[test]
    fn eslint_and_ruff_json_is_read() {
        let root = folder("lint");
        let file = |name: &str| root.join(name).to_string_lossy().into_owned();
        let out = json!([{ "filePath": file("src/a.ts"), "messages": [
            { "ruleId": "no-unused-vars", "severity": 1, "message": "unused", "line": 1, "column": 5, "endLine": 1, "endColumn": 6 },
            { "ruleId": null, "severity": 2, "message": "Parsing error", "line": 1, "column": 1 },
        ] }, { "filePath": file(".env"), "messages": [{ "severity": 2, "message": "no", "line": 1, "column": 1 }] }]);
        let found = eslint(&out.to_string(), &root);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].severity, found[0].code.as_str(), found[0].end_col),
            (Severity::Warning, "no-unused-vars", 6)
        );
        assert_eq!((found[1].severity, found[1].end_line), (Severity::Error, 1));

        let out = json!([
            { "code": "F401", "message": "`os` imported but unused", "filename": file("app.py"),
              "location": { "row": 1, "column": 8 }, "end_location": { "row": 1, "column": 10 } },
            { "code": null, "message": "SyntaxError", "filename": file("app.py"),
              "location": { "row": 1, "column": 1 }, "end_location": { "row": 1, "column": 1 } },
        ]);
        let found = ruff(&out.to_string(), &root);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].path.as_str(), found[0].col, found[0].end_col), ("app.py", 8, 10));
        assert_eq!((found[0].severity, found[1].severity), (Severity::Warning, Severity::Error));
        assert!(ruff("not json", &root).is_empty() && eslint("", &root).is_empty());
    }

    #[test]
    fn a_seat_reads_the_last_report_and_may_not_check() {
        let root = folder("told");
        let project = Project::new("app", &root);
        let problem = |path: &str, severity| Problem {
            path: path.into(),
            line: 3,
            col: 2,
            end_line: 3,
            end_col: 4,
            severity,
            source: "cargo".into(),
            code: "E1".into(),
            message: "bad\nmore".into(),
            rendered: "whole".into(),
        };
        let report = Report {
            at: now() + 100,
            ran: vec![
                Ran { name: "cargo".into(), failed: None },
                Ran { name: "tsc".into(), failed: Some("no".into()) },
            ],
            problems: vec![problem("src/main.rs", Severity::Error), problem("app.py", Severity::Warning)],
        };
        let said = told(&project, &report, "", false, true, now() + 100);
        assert!(said.contains("by cargo, tsc (failed: no); 1 errors, 1 other"), "{said}");
        assert!(said.contains("app/src/main.rs:3:2 error [E1]: bad\nwhole"), "{said}");
        assert!(!told(&project, &report, "src", true, false, now()).contains("app.py"));

        keep(&root, &report);
        let projects = [project];
        let said = Diagnostics.call(&projects, "list", &json!({ "path": "app/src", "errors_only": true })).unwrap();
        assert!(said.contains("app/src/main.rs:3:2") && !said.contains("app.py"), "{said}");
        assert!(Diagnostics.call(&projects, "list", &json!({ "path": "nope" })).is_err());
        assert!(workspace::allowed(Actor::Seat(crate::turns::Who::new("Claude")), Op::Check).is_err());
        let _ = std::fs::remove_file(kept_at(&root));
    }

    #[test]
    fn a_crate_with_a_type_error_is_found_where_it_is() {
        if backend::find("cargo.exe").or_else(|| backend::find("cargo")).is_none() {
            return;
        }
        let root = folder("crate");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"rtdiag\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
        )
        .unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {\n    let a: u8 = \"x\";\n}\n").unwrap();
        let project = Project::new("crate", &root);
        let report = check(&Config::default(), &project).unwrap();
        let error = report.problems.iter().find(|p| p.severity == Severity::Error).expect("an error");
        assert_eq!((error.path.as_str(), error.line, error.code.as_str()), ("src/main.rs", 2, "E0308"));
        assert_eq!(cached(&project).unwrap().problems, report.problems);
        let _ = std::fs::remove_file(kept_at(&root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
