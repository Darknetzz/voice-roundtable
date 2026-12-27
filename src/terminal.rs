//! Terminals in a project's folder: a shell on a pseudo-terminal (on Windows ConPTY, so no console
//! window shows), for the user alone. What it prints goes to whoever opened it and nowhere else: no
//! seat sees a terminal or types in one. Where a terminal may start is not decided here: the
//! window gets the folder from `workspace::folder`.

use crate::config;
use anyhow::{Context, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// What a terminal tells whoever opened it.
pub enum Told {
    /// What the shell printed, as it came: a character may be split over two of these.
    Printed(Vec<u8>),
    /// The shell ended.
    Ended,
}

struct Open {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

/// The terminals that are open, each by a number. Clones share them.
#[derive(Clone, Default)]
pub struct Terminals(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    last: u32,
    open: HashMap<u32, Open>,
}

/// The program a terminal runs and what it is started with: the one in the settings, else
/// PowerShell, the new one (`pwsh`) if it is installed. Not on Windows, it is the user's own shell (`login`).
pub fn shell(settings: &config::Terminal, has_pwsh: bool, login: Option<String>) -> (String, Vec<String>) {
    match settings.shell.trim() {
        "" if !cfg!(windows) => {
            (login.filter(|shell| !shell.is_empty()).unwrap_or_else(|| "/bin/sh".into()), Vec::new())
        }
        "" if has_pwsh => ("pwsh.exe".into(), vec!["-NoLogo".into()]),
        "" => ("powershell.exe".into(), vec!["-NoLogo".into()]),
        own => (own.into(), settings.args.clone()),
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows: rows.clamp(2, 500), cols: cols.clamp(2, 1000), pixel_width: 0, pixel_height: 0 }
}

impl Terminals {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Start the shell in `folder` and say its number. `tell` hears what it prints and when it
    /// ends, by that number, from threads of the terminal's own.
    pub fn open(
        &self,
        settings: &config::Terminal,
        folder: &Path,
        cols: u16,
        rows: u16,
        tell: impl Fn(u32, Told) + Send + Sync + 'static,
    ) -> Result<u32> {
        let (exe, args) = shell(settings, crate::backend::find("pwsh.exe").is_some(), std::env::var("SHELL").ok());
        let pair = native_pty_system().openpty(size(cols, rows)).context("opening a terminal")?;
        let mut command = CommandBuilder::new(&exe);
        command.args(&args);
        command.cwd(folder);
        for key in crate::backend::withheld() {
            command.env_remove(key);
        }
        command.env("TERM", "xterm-256color");
        let mut child = pair.slave.spawn_command(command).with_context(|| format!("starting {exe}"))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().context("reading the terminal")?;
        let writer = pair.master.take_writer().context("writing to the terminal")?;
        let id = {
            let mut inner = self.inner();
            inner.last += 1;
            let id = inner.last;
            inner.open.insert(id, Open { master: pair.master, writer, killer: child.clone_killer() });
            id
        };
        // Reads until the pseudo-terminal closes, so the last of what was printed comes before
        // the end is told.
        let tell = Arc::new(tell);
        let end = {
            let (all, tell, told) = (self.clone(), tell.clone(), AtomicBool::new(false));
            Arc::new(move || {
                if !told.swap(true, Ordering::Relaxed) {
                    all.inner().open.remove(&id);
                    tell(id, Told::Ended);
                }
            })
        };
        let (reading, read) = mpsc::channel::<()>();
        let at_end = end.clone();
        std::thread::spawn(move || {
            // Dropped as the reading ends, which the thread below hears.
            let _reading = reading;
            let mut chunk = [0u8; 16 * 1024];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                tell(id, Told::Printed(chunk[..n].to_vec()));
            }
            // On Linux the reading ends by itself with the shell, maybe before the thread below knows of it.
            at_end();
        });
        let all = self.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            // Dropping its end closes the pseudo-terminal, which ends the reading above. Not on Linux: there it goes on
            // while something the shell left in the background holds the terminal, so the end is told without it.
            all.inner().open.remove(&id);
            if cfg!(unix) && read.recv_timeout(Duration::from_millis(500)) == Err(RecvTimeoutError::Timeout) {
                end();
            }
        });
        Ok(id)
    }

    /// Type into a terminal.
    pub fn write(&self, id: u32, typed: &[u8]) -> Result<()> {
        let mut inner = self.inner();
        let open = inner.open.get_mut(&id).context("that terminal has ended")?;
        open.writer.write_all(typed).and_then(|()| open.writer.flush()).context("writing to the terminal")
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) {
        if let Some(open) = self.inner().open.get(&id) {
            let _ = open.master.resize(size(cols, rows));
        }
    }

    /// Stop what runs in a terminal and close it.
    pub fn close(&self, id: u32) {
        // Taken out first: the thread that waits for the shell locks this too.
        let open = self.inner().open.remove(&id);
        if let Some(mut open) = open {
            let _ = open.killer.kill();
        }
    }

    /// Stop them all: the app is closing, or another conversation opens.
    pub fn close_all(&self) {
        let all: Vec<Open> = self.inner().open.drain().map(|(_, open)| open).collect();
        for mut open in all {
            let _ = open.killer.kill();
        }
    }

    pub fn count(&self) -> usize {
        self.inner().open.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_is_the_systems_unless_set() {
        let mut settings = config::Terminal::default();
        let shell = |settings: &config::Terminal, has_pwsh| super::shell(settings, has_pwsh, Some("/bin/zsh".into()));
        // Arguments belong to a shell of one's own.
        settings.args = vec!["--login".into()];
        if cfg!(windows) {
            assert_eq!(shell(&settings, true).0, "pwsh.exe");
            assert_eq!(shell(&settings, false), ("powershell.exe".to_string(), vec!["-NoLogo".to_string()]));
            assert_eq!(shell(&settings, true).1, ["-NoLogo"]);
        } else {
            assert_eq!(shell(&settings, true), ("/bin/zsh".to_string(), Vec::new()));
            assert_eq!(super::shell(&settings, false, None).0, "/bin/sh");
        }
        settings.shell = r" C:\Program Files\Git\bin\bash.exe ".into();
        assert_eq!(
            shell(&settings, true),
            (r"C:\Program Files\Git\bin\bash.exe".to_string(), vec!["--login".to_string()])
        );
    }

    #[test]
    fn a_claude_code_sessions_variables_are_withheld() {
        use crate::backend::withholds;
        assert!(withholds("CLAUDECODE") && withholds("claude_code_entrypoint") && withholds("Claude_X"));
        assert!(!withholds("PATH") && !withholds("ANTHROPIC_API_KEY") && !withholds("MY_CLAUDE"));
    }

    /// A real shell: it starts in the folder, prints, takes what is typed and ends.
    #[test]
    fn a_shell_runs_in_its_folder() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let folder = crate::workspace::plain(&folder);
        let (exe, args, typed) = if cfg!(windows) {
            ("cmd.exe", vec!["/Q".into()], &b"echo it-works & cd\r\nexit\r\n"[..])
        } else {
            ("/bin/sh", Vec::new(), &b"echo it-works; pwd; exit\n"[..])
        };
        let settings = config::Terminal { shell: exe.into(), args, ..Default::default() };
        let (send, heard) = std::sync::mpsc::channel();
        let terminals = Terminals::default();
        let id = terminals
            .open(&settings, &folder, 200, 30, move |id, told| {
                let _ = send.send((id, told));
            })
            .unwrap();
        terminals.write(id, typed).unwrap();
        let mut printed = Vec::new();
        let ended = loop {
            match heard.recv_timeout(std::time::Duration::from_secs(20)) {
                Ok((from, Told::Printed(bytes))) if from == id => {
                    // Windows asks where the cursor is and waits for the answer, which the
                    // page's terminal gives by itself.
                    if bytes.windows(4).any(|part| part == b"\x1b[6n") {
                        terminals.write(id, b"\x1b[1;1R").unwrap();
                    }
                    printed.extend(bytes);
                }
                Ok((from, Told::Ended)) if from == id => break true,
                Ok(_) => {}
                Err(_) => break false,
            }
        };
        let printed = String::from_utf8_lossy(&printed).to_lowercase();
        assert!(ended, "the shell did not end: {printed}");
        assert!(printed.contains("it-works"), "{printed}");
        let name = folder.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(printed.contains(&name), "{printed}");
        assert_eq!(terminals.count(), 0);
        assert!(terminals.write(id, b"x").is_err());
    }
    /// What a shell leaves running holds the terminal: its end is told all the same, once.
    #[cfg(unix)]
    #[test]
    fn a_shell_ends_though_a_job_of_it_runs() {
        let settings = config::Terminal { shell: "/bin/sh".into(), ..Default::default() };
        let (send, heard) = mpsc::channel();
        let terminals = Terminals::default();
        let id = terminals
            .open(&settings, &std::env::temp_dir(), 80, 24, move |_, told| {
                let _ = matches!(told, Told::Ended).then(|| send.send(()));
            })
            .unwrap();
        // Deaf to the hangup the shell's end brings.
        terminals.write(id, b"(trap '' HUP; exec sleep 8) & sleep 1; exit\n").unwrap();
        assert!(heard.recv_timeout(Duration::from_secs(6)).is_ok(), "the end was not told");
        assert_eq!(terminals.count(), 0);
        assert!(heard.recv_timeout(Duration::from_secs(10)).is_err(), "it was told twice");
    }
}
