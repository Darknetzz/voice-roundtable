//! Where replies come from. `Backend` is the seam: today every model is reached through
//! its command-line tool; a direct API client only has to implement the same trait.

use crate::config::Config;
use crate::turns::Who;
use anyhow::{Context, Result, bail};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub trait Backend: Send + Sync {
    /// Blocks until the model has answered. Returns early with an error once `cancel` is set.
    fn reply(&self, system: &str, transcript: &str, cancel: &AtomicBool) -> Result<String>;
}

/// The instructions each model gets. `others` are the other models in the call; `solo`
/// means Kriss addressed only this model.
pub fn system_prompt(who: Who, others: &[Who], solo: bool, language: &str) -> String {
    let me = who.name();
    let names: Vec<&str> = others.iter().map(|w| w.name()).collect();
    let (call, manners) = if names.is_empty() {
        (
            format!("You are {me}, an AI assistant in a live spoken call with Kriss, a human."),
            "Speak only as yourself and never write lines for Kriss.".to_string(),
        )
    } else {
        let them = names.join(" and ");
        (
            format!(
                "You are {me}, one of {} AI assistants in a live spoken group call with Kriss, the human \
                 moderator, and {them}.",
                names.len() + 1
            ),
            format!(
                "Speak only as yourself and never write lines for Kriss or {them}. You may agree with, \
                 disagree with or build on what the others said."
            ),
        )
    };
    let handoff = if solo || others.is_empty() {
        "Kriss addressed only you, so end your reply with the tag @kriss.".to_string()
    } else {
        let tags: Vec<String> = others.iter().map(|w| format!("@{}", w.tag())).collect();
        format!(
            "End your reply with exactly one tag: {} if you are asking that assistant a direct question \
             it should answer now, otherwise @kriss.",
            tags.join(" or ")
        )
    };
    format!(
        "{call} Your reply is read aloud by a text-to-speech voice. Kriss may speak English or \
         Norwegian; always reply in {language}. Use one to three short spoken sentences: no markdown, \
         lists, emojis or stage directions. {manners} {handoff} Conversation only: never use tools or \
         take actions."
    )
}

/// A model reached by starting its CLI once per reply.
#[derive(Clone)]
pub struct Cli {
    exe: PathBuf,
    args: Vec<String>,
    /// Flag that selects the model, and the model. Empty leaves the CLI's default.
    model: (&'static str, String),
    /// Claude and Grok take the instructions as an argument; Codex only reads stdin.
    system_as_arg: bool,
    timeout: Duration,
}

impl Cli {
    /// The CLI for a model, set up for plain conversation: no tools, no project files.
    pub fn for_seat(who: Who, config: &Config) -> Result<Cli> {
        let cli = match who {
            Who::Claude => Cli::claude()?,
            Who::Gpt => Cli::codex()?,
            Who::Grok => Cli::grok()?,
        };
        Ok(cli.tuned(&config.seat(who).model, config.request_timeout_secs))
    }

    fn claude() -> Result<Cli> {
        let exe = find("claude.exe").context("claude.exe not found on PATH or in ~/.local/bin")?;
        let args = [
            "-p",
            "--tools",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--setting-sources",
            "",
            "--settings",
            r#"{"disableAllHooks":true}"#,
            "--no-session-persistence",
        ];
        Ok(Cli {
            exe,
            args: args.map(String::from).to_vec(),
            model: ("--model", String::new()),
            system_as_arg: true,
            timeout: Duration::ZERO,
        })
    }

    fn codex() -> Result<Cli> {
        let exe = find("codex.exe")
            .or_else(codex_store_install)
            .context("codex.exe not found on PATH or as the Codex Store app")?;
        let args = [
            "exec",
            "--ephemeral",
            "--skip-git-repo-check",
            "--ignore-user-config",
            "--ignore-rules",
            "--sandbox",
            "read-only",
            "--disable",
            "shell_tool",
            "--disable",
            "unified_exec",
            "--disable",
            "apps",
            "--disable",
            "plugins",
            "--disable",
            "hooks",
            "--disable",
            "multi_agent",
            "-c",
            "web_search=\"disabled\"",
            "-c",
            "project_doc_max_bytes=0",
        ];
        Ok(Cli {
            exe,
            args: args.map(String::from).to_vec(),
            model: ("-m", String::new()),
            system_as_arg: false,
            timeout: Duration::ZERO,
        })
    }

    fn grok() -> Result<Cli> {
        let exe = find("grok.exe").or_else(|| in_home(".grok/bin/grok.exe")).context("grok.exe not found")?;
        let args = ["-p", "--tools", "", "--disable-web-search", "--no-memory", "--no-subagents", "--no-plan"];
        Ok(Cli {
            exe,
            args: args.map(String::from).to_vec(),
            model: ("-m", String::new()),
            system_as_arg: true,
            timeout: Duration::ZERO,
        })
    }

    /// The same CLI with another model and timeout.
    pub fn tuned(&self, model: &str, timeout_secs: u64) -> Cli {
        Cli {
            model: (self.model.0, model.trim().to_string()),
            timeout: Duration::from_secs(timeout_secs.max(5)),
            ..self.clone()
        }
    }
}

impl Backend for Cli {
    fn reply(&self, system: &str, transcript: &str, cancel: &AtomicBool) -> Result<String> {
        static RUN: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "roundtable-{}-{}",
            std::process::id(),
            RUN.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        let result = self.run(&dir, system, transcript, cancel);
        let _ = std::fs::remove_dir_all(&dir);
        result
    }
}

impl Cli {
    fn run(&self, dir: &Path, system: &str, transcript: &str, cancel: &AtomicBool) -> Result<String> {
        let mut command = quiet(&self.exe);
        command.args(&self.args);
        let mut input = format!("Call transcript so far:\n{transcript}\n");
        if !self.model.1.is_empty() {
            command.args([self.model.0, &self.model.1]);
        }
        if self.system_as_arg {
            command.args(["--system-prompt", system]);
        } else {
            command.arg("-");
            input = format!("{system}\n\n{input}");
        }
        // A Claude Code session's own variables break a nested `claude` login.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().to_uppercase().starts_with("CLAUDE") {
                command.env_remove(key);
            }
        }
        let mut child = command
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {}", self.exe.display()))?;

        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
        let drain = |mut pipe: Box<dyn Read + Send>| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe.read_to_end(&mut bytes);
                String::from_utf8_lossy(&bytes).into_owned()
            })
        };
        let stdout = drain(Box::new(child.stdout.take().unwrap()));
        let stderr = drain(Box::new(child.stderr.take().unwrap()));

        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            let timed_out = started.elapsed() > self.timeout;
            if timed_out || cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                bail!(if timed_out { "timed out" } else { "cancelled" });
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = writer.join();
        let (out, err) = (stdout.join().unwrap_or_default(), stderr.join().unwrap_or_default());
        if !status.success() {
            let detail = if err.trim().is_empty() { out } else { err };
            let detail = detail.trim();
            let tail: String = detail.chars().skip(detail.chars().count().saturating_sub(300)).collect();
            bail!("{tail}");
        }
        Ok(out)
    }
}

/// A command that does not flash a console window.
pub fn quiet(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

fn find(exe: &str) -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file());
    on_path.or_else(|| in_home(&format!(".local/bin/{exe}")))
}

fn in_home(file: &str) -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("USERPROFILE")?).join(file)).filter(|p| p.is_file())
}

/// Codex from the Microsoft Store is not on PATH. Asked once, at startup.
fn codex_store_install() -> Option<PathBuf> {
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
