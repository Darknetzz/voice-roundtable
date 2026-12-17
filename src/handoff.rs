//! Work handed to a project's code agent: Claude Code or Codex, run once per task in the
//! project's folder, where it may change files. Unlike a seat's CLI it keeps your own settings,
//! so your permission rules decide what else it may do; edits are let through.

use crate::backend::{codex_store_install, find, quiet};
use crate::project::{Coder, Project};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::io::{Read, Write};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What the code agent said when it was done, and the session to go on with next time.
#[derive(Debug, PartialEq)]
pub struct Report {
    pub text: String,
    pub session: Option<String>,
}

/// What the code agent is told: the work, where it came from, and how to answer.
pub fn prompt(by: &str, human: &str, task: &str) -> String {
    let from = if by == human { human.to_string() } else { format!("{by}, an assistant in a call with {human}") };
    format!(
        "This work was handed to you from a spoken conversation by {from}. Do it in this project, then \
         answer with a short summary of what you did and anything left to do, in two or three plain \
         sentences: it is read aloud.\n\n{task}"
    )
}

/// Run the work, until it is done, `limit` passes or `cancel` is set.
pub fn run(project: &Project, prompt: &str, limit: Duration, cancel: &AtomicBool) -> Result<Report> {
    let session = project.session.as_deref().filter(|id| !id.trim().is_empty());
    let (exe, args): (_, Vec<String>) = match project.coder {
        Coder::Claude => {
            let exe = find("claude.exe").context("claude.exe not found on PATH or in ~/.local/bin")?;
            let mut args: Vec<String> =
                ["-p", "--permission-mode", "acceptEdits", "--output-format", "json"].map(String::from).into();
            if let Some(id) = session {
                args.extend(["--resume".to_string(), id.to_string()]);
                if project.fork {
                    args.push("--fork-session".into());
                }
            }
            (exe, args)
        }
        Coder::Codex => {
            let exe = find("codex.exe")
                .or_else(codex_store_install)
                .context("codex.exe not found on PATH or as the Codex Store app")?;
            let mut args: Vec<String> =
                ["exec", "--json", "--skip-git-repo-check", "--sandbox", "workspace-write"].map(String::from).into();
            if let Some(id) = session {
                args.extend(["resume".to_string(), id.to_string()]);
            }
            args.push("-".into());
            (exe, args)
        }
    };
    anyhow::ensure!(project.path.is_dir(), "the folder {} is gone", project.path.display());
    let mut command = quiet(&exe);
    command.args(&args).current_dir(&project.path);
    // A Claude Code session's own variables break a nested `claude` login.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("CLAUDE") {
            command.env_remove(key);
        }
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
    let mut stdin = child.stdin.take().unwrap();
    let input = prompt.to_string();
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
        let late = started.elapsed() > limit;
        if late || cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!(if late { "timed out" } else { "stopped" });
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let _ = writer.join();
    let (out, err) = (stdout.join().unwrap_or_default(), stderr.join().unwrap_or_default());
    let report = match project.coder {
        Coder::Claude => claude_report(&out),
        Coder::Codex => codex_report(&out),
    };
    match report {
        Ok(report) => Ok(report),
        Err(_) if !status.success() => {
            let detail = if err.trim().is_empty() { out } else { err };
            let detail = detail.trim();
            bail!("{}", detail.chars().skip(detail.chars().count().saturating_sub(300)).collect::<String>())
        }
        Err(e) => Err(e),
    }
}

/// Claude Code's `--output-format json`: one result object.
fn claude_report(out: &str) -> Result<Report> {
    let result: Value = out
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line.trim()).ok().filter(|v: &Value| v["type"] == "result"))
        .context("Claude Code gave no result")?;
    let text = result["result"].as_str().unwrap_or("").trim().to_string();
    if result["is_error"].as_bool().unwrap_or(false) {
        bail!("{}", if text.is_empty() { result["subtype"].as_str().unwrap_or("it failed") } else { &text });
    }
    Ok(Report { text, session: result["session_id"].as_str().map(String::from) })
}

/// Codex's `--json` events: its thread, then its messages; the last one is the report.
fn codex_report(out: &str) -> Result<Report> {
    let (mut session, mut text, mut failed) = (None, None, None);
    for event in out.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
        match event["type"].as_str().unwrap_or("") {
            "thread.started" => session = event["thread_id"].as_str().map(String::from),
            "item.completed" if event["item"]["type"] == "agent_message" => {
                text = event["item"]["text"].as_str().map(String::from);
            }
            "turn.failed" => failed = event["error"]["message"].as_str().map(String::from),
            "error" => failed = failed.or_else(|| event["message"].as_str().map(String::from)),
            _ => {}
        }
    }
    match (text, failed) {
        (_, Some(why)) => bail!("{why}"),
        (Some(text), None) => Ok(Report { text: text.trim().to_string(), session }),
        (None, None) => bail!("Codex gave no answer"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_codes_result_is_its_report() {
        let out =
            r#"{"type":"result","subtype":"success","is_error":false,"result":" Added the line. ","session_id":"abc"}"#;
        assert_eq!(claude_report(out).unwrap(), Report { text: "Added the line.".into(), session: Some("abc".into()) });
        let failed = r#"{"type":"result","subtype":"error_max_turns","is_error":true,"session_id":"abc"}"#;
        assert_eq!(claude_report(failed).unwrap_err().to_string(), "error_max_turns");
        assert!(claude_report("not json").is_err());
    }

    #[test]
    fn codexs_last_message_is_its_report() {
        let out = [
            r#"{"type":"thread.started","thread_id":"t-1"}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Looking."}}"#,
            r#"{"type":"item.completed","item":{"type":"command_execution","command":"ls"}}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Done it."}}"#,
            r#"{"type":"turn.completed"}"#,
        ];
        assert_eq!(
            codex_report(&out.join("\n")).unwrap(),
            Report { text: "Done it.".into(), session: Some("t-1".into()) }
        );
        let failed = [
            r#"{"type":"thread.started","thread_id":"t-1"}"#,
            r#"{"type":"turn.failed","error":{"message":"no access"}}"#,
        ];
        assert_eq!(codex_report(&failed.join("\n")).unwrap_err().to_string(), "no access");
    }

    #[test]
    fn the_code_agent_is_told_who_sent_the_work() {
        assert!(prompt("Claude", "Ada", "Fix it.").starts_with(
            "This work was handed to you from a spoken conversation by Claude, an assistant in a call with Ada."
        ));
        assert!(prompt("Ada", "Ada", "Fix it.").ends_with("by Ada. Do it in this project, then answer with a short summary of what you did and anything left to do, in two or three plain sentences: it is read aloud.\n\nFix it."));
    }
}
