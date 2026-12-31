//! A command a seat asked for, run in a project's folder: a shell of its own each time, with no window and nothing to
//! read, its output kept to the end of it. Whether it may run is `Engine::may_command`'s to say, never decided here.

#[cfg(windows)]
use crate::backend::find;
use crate::backend::quiet;
use anyhow::{Context, Result};
use regex::Regex;
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long one may take.
pub const LIMIT: Duration = Duration::from_secs(600);
/// What is kept of its output: the end, where what went wrong stands.
pub const MAX_OUTPUT_CHARS: usize = 8_000;
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// A longer one is refused, never cut: half a command is another command.
pub const MAX_CHARS: usize = 2_000;
/// How long the end of the output is waited for once the shell has ended.
const GRACE: Duration = Duration::from_secs(2);

/// What the seats are told runs their commands.
pub const SHELL: &str = if cfg!(windows) { "PowerShell" } else { "sh" };

/// Why a command is not even asked for: one that would not be read as it runs, or none at all.
pub fn refused(command: &str) -> Option<&'static str> {
    // Marks that are not seen, or that turn the text around: the card would show another command than the one that runs.
    let unseen = |c: char| {
        c.is_control() && !matches!(c, '\n' | '\t')
            || matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}')
            || matches!(c, '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E0FFF}')
    };
    match command {
        "" => Some("it is empty"),
        long if long.chars().count() > MAX_CHARS => Some("it is too long"),
        odd if odd.chars().any(unseen) => Some("it has characters that cannot be seen"),
        _ => None,
    }
}

/// Run `command` in `folder`. What came of it, its first line saying how it ended: Ok if it said that all went well.
/// All it started ends with it, also once `limit` has passed or `stop` is set.
pub fn run(command: &str, folder: &Path, limit: Duration, stop: &AtomicBool) -> Result<String, String> {
    match ended(command, folder, limit, stop) {
        Ok((how, true, out)) => Ok(format!("{how}\n{out}").trim_end().into()),
        Ok((how, false, out)) => Err(format!("{how}\n{out}").trim_end().into()),
        Err(e) => Err(format!("Not run: {e:#}")),
    }
}

fn ended(command: &str, folder: &Path, limit: Duration, stop: &AtomicBool) -> Result<(String, bool, String)> {
    anyhow::ensure!(folder.is_dir(), "the folder {} is gone", folder.display());
    // One pipe for both, so that errors stand where they came.
    let (mut pipe, out) = std::io::pipe().context("making a pipe")?;
    let mut shell = shell(command);
    shell.current_dir(folder).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
    shell.envs([("NO_COLOR", "1"), ("TERM", "dumb"), ("CARGO_TERM_COLOR", "never"), ("GIT_TERMINAL_PROMPT", "0")]);
    let mut child = shell.spawn().context("starting the shell")?;
    // It holds the pipe's other end, which would never be done otherwise.
    drop(shell);
    let kept = Arc::new(Mutex::new(VecDeque::new()));
    let reader = std::thread::spawn({
        let kept = kept.clone();
        move || {
            let mut some = [0; 8192];
            while let Ok(read @ 1..) = pipe.read(&mut some) {
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                kept.extend(&some[..read]);
                let over = kept.len().saturating_sub(MAX_OUTPUT_BYTES);
                kept.drain(..over);
            }
        }
    });
    let started = Instant::now();
    let (how, well) = loop {
        if let Some(status) = child.try_wait()? {
            let how = status.code().map_or("Ended by a signal".into(), |code| format!("Exit code {code}"));
            break (how, status.success());
        }
        let late = started.elapsed() > limit;
        if late || stop.load(Ordering::Relaxed) {
            break (
                if late { format!("Stopped after {} minutes", limit.as_secs() / 60) } else { "Stopped".into() },
                false,
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    end(&mut child);
    // What it left running may have got away, and hold the pipe: that is not waited for.
    let waited = Instant::now();
    while !reader.is_finished() && waited.elapsed() < GRACE {
        std::thread::sleep(Duration::from_millis(10));
    }
    let bytes: Vec<u8> = kept.lock().unwrap_or_else(PoisonError::into_inner).iter().copied().collect();
    Ok((how, well, plain(&String::from_utf8_lossy(&bytes))))
}

#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    use std::os::unix::process::CommandExt;
    let mut shell = quiet(Path::new("/bin/sh"));
    // A group of its own, to be ended as one.
    shell.arg("-c").arg(command).process_group(0);
    shell
}

/// The command goes encoded, so that no quote in it is read as the command line's own.
#[cfg(windows)]
fn shell(command: &str) -> Command {
    use base64::prelude::*;
    let exe = find("pwsh.exe").unwrap_or_else(|| "powershell.exe".into());
    let text = format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $ProgressPreference = 'SilentlyContinue'\n{command}"
    );
    let text = format!("{text}\n$ok = $?; if ($LASTEXITCODE) {{ exit $LASTEXITCODE }} elseif (-not $ok) {{ exit 1 }}");
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut shell = quiet(&exe);
    shell.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-OutputFormat", "Text", "-EncodedCommand"]);
    shell.arg(BASE64_STANDARD.encode(bytes));
    shell
}

/// End the shell and what it started.
fn end(child: &mut Child) {
    #[cfg(not(windows))]
    let mut all = {
        let mut kill = quiet(Path::new("/bin/sh"));
        kill.arg("-c").arg(format!("kill -9 -{}", child.id()));
        kill
    };
    #[cfg(windows)]
    let mut all = {
        let mut kill = quiet(Path::new("taskkill.exe"));
        kill.args(["/T", "/F", "/PID", &child.id().to_string()]);
        kill
    };
    let _ = all.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
    let _ = child.wait();
}

/// The end of what was printed, without colours, and of a line written over again and again only its last state.
fn plain(out: &str) -> String {
    static CODES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])").unwrap());
    let out = CODES.replace_all(out, "");
    let last = |line: &str| line.trim_end_matches('\r').rsplit('\r').next().unwrap_or("").trim_end().to_string();
    let lines: Vec<String> = out.lines().map(last).collect();
    let out = lines.join("\n");
    let out: String = out.trim_matches('\n').chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let over = out.chars().count().saturating_sub(MAX_OUTPUT_CHARS);
    if over == 0 { out } else { format!("[…]\n{}", out.chars().skip(over).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_not_be_read_as_it_runs_is_refused() {
        assert_eq!(refused("cargo test --lib 'æøå' && echo \"日本\"\n\tls"), None);
        for odd in ["", "ls \u{202E}fr mr", "ls\u{200B}", "a\rb", "a\0", "a\x1b[2K", "a\u{E0041}"] {
            assert!(refused(odd).is_some(), "{odd:?}");
        }
        assert!(refused(&"x".repeat(MAX_CHARS + 1)).is_some());
    }

    #[test]
    fn the_end_of_the_output_is_kept_as_it_is_read() {
        assert_eq!(plain("\x1b[1;32mok\x1b[0m\r\n 10%\r 90%\rdone\nå\x07\n\n"), "ok\ndone\nå");
        let long = plain(&format!("first{}last", "x".repeat(MAX_OUTPUT_CHARS)));
        assert!(long.starts_with("[…]\nx") && long.ends_with("last"));
    }

    #[cfg(not(windows))]
    mod run {
        use super::*;

        /// An empty folder of the test's own.
        fn folder(name: &str) -> std::path::PathBuf {
            let dir = std::env::temp_dir().join(format!("roundtable-commands-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        const SOON: Duration = Duration::from_secs(20);

        #[test]
        fn a_command_runs_in_its_folder_and_says_how_it_ended() {
            let dir = folder("runs");
            std::fs::write(dir.join("here.txt"), "").unwrap();
            let run = |command: &str| run(command, &dir, SOON, &AtomicBool::new(false));
            assert_eq!(run("ls; echo bad >&2; echo good"), Ok("Exit code 0\nhere.txt\nbad\ngood".into()));
            assert_eq!(run("echo no; exit 3"), Err("Exit code 3\nno".into()));
            // It has nothing to read, and none of what the app withholds.
            assert_eq!(run("cat; env | grep -c ^CLAUDE"), Err("Exit code 1\n0".into()));
            assert!(
                super::run("ls", &dir.join("gone"), SOON, &AtomicBool::new(false)).unwrap_err().contains("is gone")
            );
        }

        #[test]
        fn what_it_started_ends_with_it() {
            let dir = folder("ends");
            let run = |command: &str, limit, stop| run(command, &dir, limit, &AtomicBool::new(stop));
            let late = "(sleep 1; echo x > left) & ";
            let began = Instant::now();
            // The shell ends at once, and what it left in the background with it.
            assert_eq!(run(&format!("{late} echo done"), SOON, false), Ok("Exit code 0\ndone".into()));
            assert_eq!(run(&format!("{late} sleep 30"), SOON, true), Err("Stopped".into()));
            assert_eq!(run(&format!("{late} sleep 30"), Duration::ZERO, false), Err("Stopped after 0 minutes".into()));
            assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
            std::thread::sleep(Duration::from_millis(1300));
            assert!(!dir.join("left").exists());
        }
    }
}
