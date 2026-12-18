//! Work handed to a project's code agent: Claude Code or Codex, run once per task in the
//! project's folder, where it may change files. Unlike a seat's CLI it keeps your own settings,
//! so your permission rules decide what else it may do; edits are let through.

use crate::backend::{Cut, Kind, claude_usage, codex_store_install, codex_usage, effort, find, quiet, run_child};
use crate::project::{Coder, Project};
use crate::turns::Usage;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// What the code agent said when it was done, and the session to go on with next time.
#[derive(Debug, PartialEq)]
pub struct Report {
    pub text: String,
    pub session: Option<String>,
    /// The tokens this run took.
    pub usage: Option<Usage>,
    /// What the session took up to now, from Codex, which counts that (`Project::spent`).
    pub spent: Option<Usage>,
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

/// The session the work goes on in, if there is one.
fn session(project: &Project) -> Option<&str> {
    project.session.as_deref().filter(|id| !id.trim().is_empty())
}

/// What the project's code agent is started with: what it may do, the model and thinking picked
/// for it, and the session to go on in, or to branch off.
fn args(project: &Project) -> Vec<String> {
    let (kind, flag, base): (_, _, &[&str]) = match project.coder {
        Coder::Claude => {
            (Kind::Claude, "--model", &["-p", "--permission-mode", "acceptEdits", "--output-format", "json"])
        }
        Coder::Codex => {
            (Kind::Codex, "-m", &["exec", "--json", "--skip-git-repo-check", "--sandbox", "workspace-write"])
        }
    };
    let mut args: Vec<String> = base.iter().map(|arg| arg.to_string()).collect();
    let model = project.model.trim();
    if !model.is_empty() {
        args.extend([flag.to_string(), model.to_string()]);
    }
    args.extend(effort(kind, &project.thinking));
    match (project.coder, session(project)) {
        (Coder::Claude, Some(id)) => {
            args.extend(["--resume".to_string(), id.to_string()]);
            if project.fork {
                args.push("--fork-session".into());
            }
        }
        // Codex takes what is above only before the subcommand.
        (Coder::Codex, Some(id)) => {
            args.extend([if project.fork { "fork" } else { "resume" }.to_string(), id.to_string(), "-".to_string()]);
        }
        (Coder::Codex, None) => args.push("-".into()),
        (Coder::Claude, None) => {}
    }
    args
}

/// Run the work, until it is done, `limit` passes or `cancel` is set.
pub fn run(project: &Project, prompt: &str, limit: Duration, cancel: &AtomicBool) -> Result<Report> {
    let exe = match project.coder {
        Coder::Claude => find("claude.exe").context("claude.exe not found on PATH or in ~/.local/bin")?,
        Coder::Codex => find("codex.exe")
            .or_else(codex_store_install)
            .context("codex.exe not found on PATH or as the Codex Store app")?,
    };
    anyhow::ensure!(project.path.is_dir(), "the folder {} is gone", project.path.display());
    let mut command = quiet(&exe);
    command.args(args(project)).current_dir(&project.path);
    let ran = match run_child(&mut command, Some(prompt.to_string()), limit, Some(cancel))? {
        Ok(ran) => ran,
        Err(Cut::Late) => bail!("timed out"),
        Err(Cut::Cancelled) => bail!("stopped"),
    };
    let report = match project.coder {
        Coder::Claude => claude_report(&ran.out),
        Coder::Codex => codex_report(&ran.out).map(|report| {
            // A resumed session's count goes on from the last one: without that, this run's is not known.
            let before = if session(project).is_some() { project.spent } else { Some(Usage::default()) };
            Report { usage: report.spent.zip(before).map(|(now, before)| now.since(before)), ..report }
        }),
    };
    match report {
        Ok(report) => Ok(report),
        Err(_) if !ran.status.success() => bail!("{}", ran.tail()),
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
    let session = result["session_id"].as_str().map(String::from);
    Ok(Report { text, session, usage: claude_usage(&result), spent: None })
}

/// Codex's `--json` events: its thread, then its messages; the last one is the report. The
/// tokens are the session's.
fn codex_report(out: &str) -> Result<Report> {
    let (mut session, mut text, mut failed, mut spent) = (None, None, None, None);
    for event in out.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
        match event["type"].as_str().unwrap_or("") {
            "thread.started" => session = event["thread_id"].as_str().map(String::from),
            "item.completed" if event["item"]["type"] == "agent_message" => {
                text = event["item"]["text"].as_str().map(String::from);
            }
            "turn.completed" => spent = codex_usage(&event),
            "turn.failed" => failed = event["error"]["message"].as_str().map(String::from),
            "error" => failed = failed.or_else(|| event["message"].as_str().map(String::from)),
            _ => {}
        }
    }
    match (text, failed) {
        (_, Some(why)) => bail!("{why}"),
        (Some(text), None) => Ok(Report { text: text.trim().to_string(), session, usage: None, spent }),
        (None, None) => bail!("Codex gave no answer"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_agent_is_started_as_the_project_says() {
        let mut project = Project::new("app", std::path::Path::new("D:/Git/app"));
        let line = |project: &Project| args(project).join(" ");
        assert_eq!(line(&project), "-p --permission-mode acceptEdits --output-format json");
        (project.model, project.thinking) = ("opus".into(), "high".into());
        (project.session, project.fork) = (Some("abc".into()), true);
        let claude = "-p --permission-mode acceptEdits --output-format json --model opus --effort high";
        assert_eq!(line(&project), format!("{claude} --resume abc --fork-session"));
        project.coder = Coder::Codex;
        let codex =
            "exec --json --skip-git-repo-check --sandbox workspace-write -m opus -c model_reasoning_effort=\"high\"";
        assert_eq!(line(&project), format!("{codex} fork abc -"));
        project.fork = false;
        assert_eq!(line(&project), format!("{codex} resume abc -"));
        // Nothing to branch off: a new session.
        (project.session, project.fork) = (None, true);
        assert_eq!(line(&project), format!("{codex} -"));
    }

    #[test]
    fn claude_codes_result_is_its_report() {
        let out = r#"{"type":"result","subtype":"success","is_error":false,"result":" Added the line. ","session_id":"abc","usage":{"input_tokens":2,"cache_creation_input_tokens":241,"cache_read_input_tokens":26100,"output_tokens":16}}"#;
        let report = claude_report(out).unwrap();
        assert_eq!((report.text.as_str(), report.session.as_deref()), ("Added the line.", Some("abc")));
        assert_eq!(report.usage, Some(Usage { input: 26343, cached: 26100, output: 16 }));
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
            r#"{"type":"turn.completed","usage":{"input_tokens":37662,"cached_input_tokens":30082,"output_tokens":22}}"#,
        ];
        let spent = Usage { input: 37662, cached: 30082, output: 22 };
        assert_eq!(
            codex_report(&out.join("\n")).unwrap(),
            Report { text: "Done it.".into(), session: Some("t-1".into()), usage: None, spent: Some(spent) }
        );
        // The run is what came after the last one.
        let before = Usage { input: 18821, cached: 11264, output: 11 };
        assert_eq!(spent.since(before), Usage { input: 18841, cached: 18818, output: 11 });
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
