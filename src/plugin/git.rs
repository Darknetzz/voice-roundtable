//! Git: what changed in a project's folder, read with the user's own `git`. Seats get
//! `status`, `log` and `diff`, which only read; the page also stages, commits, pushes and
//! syncs, as the user. Nothing `project::denied` is shown or staged: every pathspec leaves those out.

use super::Plugin;
use crate::backend;
use crate::config::Config;
use crate::project::{self, Project};
use crate::workspace::{self, Actor, Op};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Component, Path};
use std::process::Stdio;

/// The most a seat's tool answer holds, in characters, as in `project.rs`.
const MAX_CHARS: usize = 20_000;
/// The most a diff shown in the window holds, in characters.
const MAX_SHOWN: usize = 400_000;
const LOG_COUNT: u64 = 20;
const MAX_LOG_COUNT: u64 = 100;
const MAX_MESSAGE: usize = 10_000;

pub struct Git;

impl Plugin for Git {
    fn id(&self) -> &'static str {
        "git"
    }

    fn name(&self) -> &'static str {
        "Git"
    }

    fn about(&self) -> &'static str {
        "Marks changed files in the tree, shows the changes and their diffs, stages, commits, pushes and syncs. Seats may read the status, log and diffs."
    }

    fn icon(&self) -> &'static str {
        "lucide/git-branch"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["core"]
    }

    fn since(&self) -> &'static str {
        "0.7.0"
    }

    fn needs(&self) -> &'static str {
        "Git, on PATH"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Changed files are marked in the tree with git's letter, and folders that hold changes with a dot.",
            "A Changes tab beside Files shows each project's branch and what has changed, staged and not.",
            "A click on a changed file opens its diff in the editor.",
            "Stage, unstage, commit, push and sync from the Changes tab.",
            "Seats can read the status, log and diffs. They cannot stage, commit or push.",
        ]
    }

    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        let path = |what: &str| json!({ "type": "string", "description": what });
        vec![
            (
                "status",
                "Shows the branch of each project's git repository and the files changed in it, staged or not.",
                json!({ "type": "object", "properties": { "path": path("Project, such as myapp; empty for every project") } }),
            ),
            (
                "log",
                "Lists the latest commits of a project, or of a file or folder in it.",
                json!({ "type": "object", "required": ["path"], "properties": {
                    "path": path("Project, file or folder, such as myapp or myapp/src/main.rs"),
                    "count": { "type": "integer", "description": "How many commits, 20 if left out, at most 100" },
                } }),
            ),
            (
                "diff",
                "Shows a diff in a project: the changes not yet staged, the staged ones, or a commit's.",
                json!({ "type": "object", "required": ["path"], "properties": {
                    "path": path("Project, file or folder, such as myapp or myapp/src"),
                    "staged": { "type": "boolean", "description": "The staged changes instead of the others" },
                    "commit": { "type": "string", "description": "A commit, such as a1b2c3d or HEAD~1: its own changes" },
                } }),
            ),
        ]
    }

    fn call(&self, projects: &[Project], tool: &str, arguments: &Value) -> Result<String> {
        let text = |key: &str| arguments[key].as_str().unwrap_or("").to_string();
        let said = match tool {
            "status" => status_told(projects, &text("path"))?,
            "log" => {
                let (project, rest) = named(projects, &text("path"))?;
                let count = arguments["count"].as_u64().unwrap_or(LOG_COUNT).clamp(1, MAX_LOG_COUNT);
                log(project, &rest, count)?
            }
            "diff" => {
                let (project, rest) = named(projects, &text("path"))?;
                let commit = Some(text("commit")).filter(|c| !c.trim().is_empty());
                diff(project, &rest, arguments["staged"].as_bool().unwrap_or(false), commit.as_deref())?
            }
            _ => bail!("there is no tool {tool}"),
        };
        Ok(cut(said, MAX_CHARS))
    }

    fn command(&self, _: &Config, projects: &[Project], name: &str, arguments: Value) -> Result<Value> {
        let user = |op| workspace::allowed(Actor::User, op);
        let project =
            projects.get(arguments["project"].as_u64().unwrap_or(u64::MAX) as usize).context("that project is gone")?;
        let path = |key: &str| checked(arguments[key].as_str().unwrap_or(""));
        let paths = || -> Result<Vec<String>> {
            let paths = arguments["paths"].as_array().context("no paths")?;
            ensure!(!paths.is_empty(), "no paths");
            paths.iter().map(|path| checked(path.as_str().unwrap_or("\u{0}"))).collect()
        };
        Ok(match name {
            "status" => {
                user(Op::List)?;
                json!(status(project)?)
            }
            "diff" => {
                user(Op::Read)?;
                let path = path("path")?;
                let text = match arguments["untracked"].as_bool().unwrap_or(false) {
                    true => untracked(project, &path)?,
                    false => diff(project, &path, arguments["staged"].as_bool().unwrap_or(false), None)?,
                };
                json!(cut(text, MAX_SHOWN))
            }
            "stage" => {
                user(Op::Stage)?;
                run(project, &["add", "-A", "--"], &specs(&paths()?), None)?;
                Value::Null
            }
            "unstage" => {
                user(Op::Stage)?;
                // `reset` works on a branch with no commit yet too, where `restore --staged` does not.
                run(project, &["reset", "-q", "--"], &specs(&paths()?), None)?;
                Value::Null
            }
            "commit" => {
                user(Op::Commit)?;
                let message = arguments["message"].as_str().unwrap_or("").trim();
                ensure!(!message.is_empty(), "the commit needs a message");
                ensure!(message.len() <= MAX_MESSAGE, "that message is too long");
                json!(told(project, &["commit", "-q", "-F", "-"], Some(message))?)
            }
            "push" => {
                user(Op::Push)?;
                json!(told(project, &["push"], None)?)
            }
            "fetch" => {
                user(Op::Fetch)?;
                fetch(project)?;
                Value::Null
            }
            "sync" => {
                for op in [Op::Fetch, Op::Pull, Op::Push] {
                    user(op)?;
                }
                json!(sync(project)?)
            }
            _ => bail!("there is no command {name}"),
        })
    }
}

/// A repository's state as the page shows it. Paths are inside the project, not the repository.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The folder is in a git repository.
    pub repo: bool,
    /// None when detached.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    /// The upstream branch is not there: deleted, or never pushed or fetched.
    pub gone: bool,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<File>,
}

/// A changed file: what changed in the index and what in the folder, by git's letters (`M`,
/// `A`, `D`, `R`, `C`, `T`, `U` for a conflict, `?` untracked), `.` for nothing.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub staged: char,
    pub unstaged: char,
    /// What a renamed or copied file was called.
    pub from: Option<String>,
}

/// `git` in a project's folder: no colours, no pager, no prompt, no fsmonitor hook, and none of
/// the variables the CLIs are started without.
fn git(project: &Project) -> Result<std::process::Command> {
    let exe =
        backend::find("git.exe").or_else(|| backend::find("git")).context("git is not installed, or not on PATH")?;
    let mut command = backend::quiet(&exe);
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C")
        .arg("-C")
        .arg(&project.path)
        .args(["-c", "core.quotepath=false", "-c", "core.fsmonitor=false", "-c", "color.ui=false"])
        .stdin(Stdio::null());
    Ok(command)
}

/// Run git with `args`, then `paths` after them, with `input` on stdin. Its output, or what it
/// said went wrong.
fn run(project: &Project, args: &[&str], paths: &[String], input: Option<&str>) -> Result<String> {
    Ok(exec(project, args, paths, input)?.0)
}

/// The same, with what it said on stderr too: where `commit` and `push` tell how it went.
fn told(project: &Project, args: &[&str], input: Option<&str>) -> Result<String> {
    let (out, err) = exec(project, args, &[], input)?;
    Ok(format!("{out}\n{err}").trim().lines().take(8).collect::<Vec<_>>().join("\n"))
}

fn exec(project: &Project, args: &[&str], paths: &[String], input: Option<&str>) -> Result<(String, String)> {
    let mut command = git(project)?;
    command.args(args).args(paths).stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().context("starting git")?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    // `diff --no-index` says 1 when the files differ.
    if !out.status.success() && !(out.status.code() == Some(1) && args.contains(&"--no-index")) {
        let said = String::from_utf8_lossy(&out.stderr);
        let said = said.trim();
        let said = if said.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { said.into() };
        bail!("{}", cut(said, 600));
    }
    Ok((String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// Fetch from the remotes, as the page does now and then. Nothing may ask for a password: the
/// Git Credential Manager is told not to either, and a fetch that needs one fails.
fn fetch(project: &Project) -> Result<()> {
    let out = git(project)?
        .env("GCM_INTERACTIVE", "never")
        .args(["fetch", "--quiet", "--no-write-fetch-head"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .context("starting git")?;
    ensure!(out.status.success(), "{}", cut(String::from_utf8_lossy(&out.stderr).trim().to_string(), 600));
    Ok(())
}

/// Fetch, then pull or push, whichever the branch is behind or ahead by. It only ever goes
/// forward: a branch that has commits its upstream lacks and the other way round is left to the
/// user. Says what it did.
fn sync(project: &Project) -> Result<String> {
    // The user pressed for it, so a sign-in may ask, unlike in `fetch`.
    run(project, &["fetch", "--quiet", "--no-write-fetch-head"], &[], None)?;
    let status = status(project)?;
    let branch = status.branch.as_deref().context("no branch is checked out")?;
    let upstream = status.upstream.as_deref().with_context(|| format!("{branch} tracks no branch to sync with"))?;
    ensure!(!status.gone, "{upstream} is not there");
    let commits = |n: u32| format!("{n} commit{}", if n == 1 { "" } else { "s" });
    Ok(match (status.ahead, status.behind) {
        (0, 0) => "Synced: nothing new".into(),
        (0, behind) => {
            run(project, &["merge", "--ff-only", "--quiet", "@{upstream}"], &[], None)?;
            format!("Pulled {}", commits(behind))
        }
        (ahead, 0) => {
            run(project, &["push", "--quiet"], &[], None)?;
            format!("Pushed {}", commits(ahead))
        }
        (ahead, behind) => bail!(
            "{branch} and {upstream} have parted: {} to push and {} to pull. Merge or rebase in a terminal, then sync",
            commits(ahead),
            commits(behind)
        ),
    })
}

/// A path the page or a seat gave, inside a project, as git takes it: `/`, no `..`, no root,
/// nothing denied. Empty is the project's own folder.
pub(super) fn checked(path: &str) -> Result<String> {
    let path = path.trim().replace('\\', "/");
    let mut parts = Vec::new();
    for part in Path::new(path.trim_matches('/')).components() {
        match part {
            Component::Normal(part) => {
                let part = part.to_string_lossy();
                ensure!(!part.contains('\u{0}'), "that is no path");
                ensure!(!project::denied(&part), "{path} may not be read");
                parts.push(part.into_owned());
            }
            Component::CurDir => {}
            _ => bail!("{path} is outside the project"),
        }
    }
    Ok(parts.join("/"))
}

/// The project a seat's path names, by its name first as in `project.rs`, and the rest.
pub(super) fn named<'a>(projects: &'a [Project], path: &str) -> Result<(&'a Project, String)> {
    let path = path.trim().replace('\\', "/");
    let path = path.trim_matches('/');
    let (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let Some(project) = projects.iter().find(|p| p.name.eq_ignore_ascii_case(name)) else {
        let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
        bail!("no project {name:?}: paths start with one of {}", names.join(", "));
    };
    Ok((project, checked(rest)?))
}

/// The pathspecs for these paths in the project's folder, and those that leave out what is
/// denied. A path is taken as it is, not as a pattern.
fn specs(paths: &[String]) -> Vec<String> {
    let mut specs: Vec<String> =
        paths.iter().map(|path| if path.is_empty() { ".".into() } else { format!(":(literal){path}") }).collect();
    specs.extend(excluded());
    specs
}

/// Pathspecs for every name `project::denied` refuses, as a file or a folder, at any depth.
fn excluded() -> Vec<String> {
    const NAMES: [&str; 14] = [
        ".git",
        ".env*",
        "id_rsa*",
        "id_ed25519*",
        "*.pem",
        "*.key",
        "*.pfx",
        "*.p12",
        "connectors.toml",
        "providers.toml",
        ".npmrc",
        ".pypirc",
        ".netrc",
        "credentials.json",
    ];
    NAMES
        .iter()
        .flat_map(|name| [format!(":(exclude,glob,icase)**/{name}"), format!(":(exclude,glob,icase)**/{name}/**")])
        .collect()
}

/// Where the project's folder is in its repository, such as `tools/app/`; None outside one.
fn prefix(project: &Project) -> Option<String> {
    let out = run(project, &["rev-parse", "--show-prefix"], &[], None).ok()?;
    Some(out.lines().next().unwrap_or("").trim().to_string())
}

pub fn status(project: &Project) -> Result<Status> {
    let Some(prefix) = prefix(project) else { return Ok(Status::default()) };
    let args = ["--no-optional-locks", "status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all", "--"];
    let out = run(project, &args, &specs(&[String::new()]), None)?;
    Ok(parsed(&out, &prefix))
}

/// `git status --porcelain=v2 -z --branch`, with paths made relative to `prefix` and any
/// outside it or denied left out.
fn parsed(out: &str, prefix: &str) -> Status {
    let mut status = Status { repo: true, ..Status::default() };
    let mut records = out.split('\0');
    while let Some(record) = records.next() {
        let (kind, rest) = record.split_once(' ').unwrap_or((record, ""));
        // How many fields come before the path, which may hold spaces.
        let fields = match kind {
            "#" => {
                header(&mut status, rest);
                continue;
            }
            "1" => 8,
            // A rename or copy: what it was called is the next record.
            "2" => 9,
            "u" => 10,
            "?" => {
                changed(&mut status, prefix, "??", rest, None);
                continue;
            }
            _ => continue,
        };
        let parts: Vec<&str> = rest.splitn(fields, ' ').collect();
        let from = if kind == "2" { records.next() } else { None };
        if let [xy, .., path] = parts[..]
            && parts.len() == fields
        {
            changed(&mut status, prefix, xy, path, from);
        }
    }
    status
}

/// A `# branch.…` line of the status.
fn header(status: &mut Status, header: &str) {
    match header.split_once(' ') {
        Some(("branch.head", head)) => status.branch = (head != "(detached)").then(|| head.to_string()),
        Some(("branch.upstream", upstream)) => {
            status.upstream = Some(upstream.to_string());
            // Until the counts, which git leaves out when there is nothing to count against.
            status.gone = true;
        }
        Some(("branch.ab", counts)) => {
            status.gone = false;
            for count in counts.split(' ') {
                let number = || count[1..].parse().unwrap_or(0);
                match count.chars().next() {
                    Some('+') => status.ahead = number(),
                    Some('-') => status.behind = number(),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// A changed file of the status, if it is in the project and not denied.
fn changed(status: &mut Status, prefix: &str, xy: &str, path: &str, from: Option<&str>) {
    let Some(path) = path.strip_prefix(prefix).filter(|path| !path.split('/').any(project::denied)) else { return };
    let mut letters = xy.chars();
    let (staged, unstaged) = (letters.next().unwrap_or('.'), letters.next().unwrap_or('.'));
    let from = from.and_then(|from| from.strip_prefix(prefix)).map(str::to_string);
    status.files.push(File { path: path.to_string(), staged, unstaged, from });
}

/// The status of a project, or of every project, in words for a seat.
fn status_told(projects: &[Project], name: &str) -> Result<String> {
    let name = name.trim().trim_matches('/');
    let chosen: Vec<&Project> =
        if name.is_empty() { projects.iter().collect() } else { vec![named(projects, name)?.0] };
    let mut told = Vec::new();
    for project in chosen {
        let status = status(project)?;
        if !status.repo {
            told.push(format!("{}: not in a git repository", project.name));
            continue;
        }
        let mut head = format!("{}: on {}", project.name, status.branch.as_deref().unwrap_or("a detached HEAD"));
        if let Some(upstream) = &status.upstream {
            head.push_str(&format!(", {} ahead and {} behind {upstream}", status.ahead, status.behind));
        }
        told.push(head);
        if status.files.is_empty() {
            told.push("  nothing changed".into());
        }
        for file in &status.files {
            let from = file.from.as_ref().map(|from| format!(" (from {from})")).unwrap_or_default();
            told.push(format!("  {}{} {}{from}", file.staged, file.unstaged, file.path));
        }
    }
    if told.iter().any(|line| line.starts_with("  ") && !line.ends_with("nothing changed")) {
        told.push("First letter: staged; second: not staged. M changed, A added, D deleted, R renamed, ? untracked, U conflict.".into());
    }
    Ok(told.join("\n"))
}

fn log(project: &Project, path: &str, count: u64) -> Result<String> {
    let count = format!("-n{count}");
    let args = ["log", "--no-decorate", "--date=short", "--format=%h %ad %an%n    %s", &count, "--"];
    let out = run(project, &args, &specs(&[path.to_string()]), None)?;
    Ok(if out.trim().is_empty() { "No commits.".into() } else { out })
}

/// A commit as git takes it from a seat: a name or hash with `~` and `^`, never an option.
fn commit_name(commit: &str) -> Result<&str> {
    let commit = commit.trim();
    let fine = |c: char| c.is_ascii_alphanumeric() || "._/~^-@{}".contains(c);
    ensure!(!commit.starts_with('-') && !commit.contains("..") && commit.chars().all(fine), "{commit} is no commit");
    Ok(commit)
}

/// The diff of a path in a project: what is not staged, what is, or a commit's own changes.
fn diff(project: &Project, path: &str, staged: bool, commit: Option<&str>) -> Result<String> {
    let mut args = vec!["--no-optional-locks"];
    let shown;
    match commit {
        Some(commit) => {
            shown = commit_name(commit)?.to_string();
            args.extend([
                "show",
                "--no-ext-diff",
                "--no-textconv",
                "--format=commit %H%nAuthor: %an%nDate: %ad%n%n%B",
                &shown,
            ]);
        }
        None => {
            args.extend(["diff", "--no-ext-diff", "--no-textconv"]);
            if staged {
                args.push("--cached");
            }
        }
    }
    args.push("--");
    let out = run(project, &args, &specs(&[path.to_string()]), None)?;
    Ok(if out.trim().is_empty() { "No changes.".into() } else { out })
}

/// An untracked file as a diff that adds it whole. Read through the workspace's check.
fn untracked(project: &Project, path: &str) -> Result<String> {
    ensure!(!path.is_empty(), "that is a folder");
    let projects = std::slice::from_ref(project);
    // The check `ws_read` makes: inside the project, links followed, nothing denied.
    let opened = workspace::read(projects, Actor::User, 0, path)?;
    let lines: Vec<String> = opened.text.lines().map(|line| format!("+{line}")).collect();
    Ok(format!("new file {path}\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{}\n", lines.len(), lines.join("\n")))
}

/// At most `most` characters, and a line saying so if there was more.
pub(super) fn cut(text: String, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}\n… cut short", &text[..at]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn porcelain_is_read_with_paths_inside_the_project() {
        let out = [
            "# branch.oid 1234",
            "# branch.head tauri",
            "# branch.upstream origin/tauri",
            "# branch.ab +2 -1",
            "1 .M N... 100644 100644 100644 aaa bbb app/src/main.rs",
            "1 A. N... 000000 100644 100644 000 ccc app/new file.txt",
            "2 R. N... 100644 100644 100644 ddd ddd R100 app/b.rs",
            "app/a.rs",
            "u UU N... 100644 100644 100644 100644 e f g app/both.rs",
            "? app/scratch.txt",
            "? app/.env.local",
            "? other/x.txt",
            "",
        ]
        .join("\0");
        let status = parsed(&out, "app/");
        assert_eq!(status.branch.as_deref(), Some("tauri"));
        assert_eq!(status.upstream.as_deref(), Some("origin/tauri"));
        assert_eq!((status.ahead, status.behind, status.gone), (2, 1, false));
        assert!(parsed("# branch.head a\0# branch.upstream origin/a\0", "").gone);
        let files: Vec<(&str, char, char, Option<&str>)> =
            status.files.iter().map(|f| (f.path.as_str(), f.staged, f.unstaged, f.from.as_deref())).collect();
        assert_eq!(
            files,
            [
                ("src/main.rs", '.', 'M', None),
                ("new file.txt", 'A', '.', None),
                ("b.rs", 'R', '.', Some("a.rs")),
                ("both.rs", 'U', 'U', None),
                ("scratch.txt", '?', '?', None),
            ]
        );
        assert_eq!(parsed("# branch.head (detached)\0", "").branch, None);
    }

    #[test]
    fn paths_stay_in_the_project_and_secrets_out() {
        assert_eq!(checked(r"src\main.rs").unwrap(), "src/main.rs");
        assert_eq!(checked("/").unwrap(), "");
        // On Linux `C:` is a folder like any other.
        let outside = if cfg!(windows) { "C:/x" } else { "../C:/x" };
        for path in ["../x", "src/../../x", outside, ".env", "a/.git/config", "keys/server.PEM"] {
            assert!(checked(path).is_err(), "{path}");
        }
        assert!(specs(&["a b".into()]).contains(&":(literal)a b".to_string()));
        assert!(commit_name("HEAD~1").is_ok() && commit_name("--output=x").is_err() && commit_name("a..b").is_err());
        assert!(workspace::allowed(Actor::Seat(crate::turns::Who::new("Claude")), Op::Commit).is_err());
        assert!(workspace::allowed(Actor::Seat(crate::turns::Who::new("Claude")), Op::Fetch).is_err());
        assert!(workspace::allowed(Actor::Seat(crate::turns::Who::new("Claude")), Op::Pull).is_err());
    }

    #[test]
    fn sync_pulls_or_pushes_and_leaves_parted_branches() {
        let Some((base, project)) = repo() else { return };
        let git = |project: &Project, args: &[&str]| run(project, args, &[], None).unwrap();
        let commit = |project: &Project, message: &str| {
            let who = ["-c", "user.name=Test", "-c", "user.email=test@example.com"];
            git(project, &[&who[..], &["commit", "-q", "--allow-empty", "-m", message]].concat());
        };
        commit(&project, "First");
        assert!(sync(&project).unwrap_err().to_string().contains("tracks no branch"));
        let (bare, other) = (base.join("bare.git"), base.join("other"));
        let (bare, there) = (bare.to_str().unwrap(), other.to_str().unwrap());
        git(&project, &["init", "-q", "--bare", "-b", "main", bare]);
        git(&project, &["remote", "add", "origin", bare]);
        git(&project, &["push", "-q", "-u", "origin", "main"]);
        git(&project, &["clone", "-q", bare, there]);
        let other = Project::new("other", &other);
        assert_eq!(sync(&project).unwrap(), "Synced: nothing new");
        commit(&project, "Second");
        assert_eq!(sync(&project).unwrap(), "Pushed 1 commit");
        assert_eq!(sync(&other).unwrap(), "Pulled 1 commit");
        commit(&project, "Mine");
        commit(&other, "Theirs");
        sync(&other).unwrap();
        assert!(sync(&project).unwrap_err().to_string().contains("have parted"));
        let status = status(&project).unwrap();
        assert_eq!((status.ahead, status.behind), (1, 1), "nothing was merged or pushed");
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A repository in a temp folder with the project `app` in a folder of it.
    fn repo() -> Option<(PathBuf, Project)> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("roundtable-git-{}-{n}", std::process::id()));
        let app = base.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let project = Project::new("app", &app);
        let top = Project::new("top", &base);
        run(&top, &["init", "-q", "-b", "main"], &[], None).ok()?;
        run(&top, &["config", "user.email", "test@example.com"], &[], None).unwrap();
        run(&top, &["config", "user.name", "Test"], &[], None).unwrap();
        std::fs::write(app.join("main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(base.join("outside.txt"), "x").unwrap();
        Some((base, project))
    }

    #[test]
    fn a_project_is_staged_committed_and_read() {
        let Some((base, project)) = repo() else { return };
        let projects = [project];
        let git = Git;
        std::fs::write(projects[0].path.join(".env"), "KEY=1").unwrap();
        let status = status(&projects[0]).unwrap();
        let paths: Vec<&str> = status.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["main.rs"], "outside.txt is not the project's and .env is denied");
        assert_eq!(status.branch.as_deref(), Some("main"));
        let ask = |name: &str, args: Value| git.command(&Config::default(), &projects, name, args);
        ask("stage", json!({ "project": 0, "paths": [""] })).unwrap();
        assert_eq!(super::status(&projects[0]).unwrap().files[0].staged, 'A');
        assert!(git.call(&projects, "diff", &json!({ "path": "app", "staged": true })).unwrap().contains("+fn main"));
        ask("commit", json!({ "project": 0, "message": "First" })).unwrap();
        assert!(super::status(&projects[0]).unwrap().files.is_empty());
        assert!(git.call(&projects, "log", &json!({ "path": "app" })).unwrap().contains("First"));
        let told = git.call(&projects, "status", &json!({})).unwrap();
        assert!(told.contains("app: on main") && told.contains("nothing changed"), "{told}");
        std::fs::write(projects[0].path.join("main.rs"), "fn main() { go() }\n").unwrap();
        assert!(
            git.call(&projects, "diff", &json!({ "path": "app/main.rs" })).unwrap().contains("+fn main() { go() }")
        );
        let untracked = ask("diff", json!({ "project": 0, "path": ".env", "untracked": true }));
        assert!(untracked.is_err());
        assert!(ask("commit", json!({ "project": 0, "message": "  " })).is_err());
        assert!(git.call(&projects, "diff", &json!({ "path": "app", "commit": "--help" })).is_err());
        // No remote: nothing to fetch, and nothing wrong. A remote that is not there fails.
        ask("fetch", json!({ "project": 0 })).unwrap();
        super::run(&projects[0], &["remote", "add", "origin", "nowhere-at-all"], &[], None).unwrap();
        assert!(ask("fetch", json!({ "project": 0 })).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }
}
