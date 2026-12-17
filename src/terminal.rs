//! Terminals in a project's folder: a shell on a pseudo-terminal (ConPTY, so no console window
//! shows), for the user alone. What it prints goes to whoever opened it and nowhere else: no
//! seat sees a terminal or types in one. Where a terminal may start is not decided here: the
//! window gets the folder from `workspace::folder`.

use crate::config;
use anyhow::{Context, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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
/// PowerShell, the new one (`pwsh`) if it is installed.
pub fn shell(settings: &config::Terminal, has_pwsh: bool) -> (String, Vec<String>) {
    match settings.shell.trim() {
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
        let (exe, args) = shell(settings, crate::backend::find("pwsh.exe").is_some());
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
        std::thread::spawn(move || {
            let mut chunk = [0u8; 16 * 1024];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                tell(id, Told::Printed(chunk[..n].to_vec()));
            }
            tell(id, Told::Ended);
        });
        let all = self.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            // Dropping its end closes the pseudo-terminal, which ends the reading above.
            all.inner().open.remove(&id);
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
    fn the_shell_is_powershell_unless_set() {
        let mut settings = config::Terminal::default();
        assert_eq!(shell(&settings, true).0, "pwsh.exe");
        assert_eq!(shell(&settings, false), ("powershell.exe".to_string(), vec!["-NoLogo".to_string()]));
        // Arguments belong to a shell of one's own.
        settings.args = vec!["--login".into()];
        assert_eq!(shell(&settings, true).1, ["-NoLogo"]);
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
    #[cfg(windows)]
    #[test]
    fn a_shell_runs_in_its_folder() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let folder = crate::workspace::plain(&folder);
        let settings = config::Terminal { shell: "cmd.exe".into(), args: vec!["/Q".into()], close_on_switch: true };
        let (send, heard) = std::sync::mpsc::channel();
        let terminals = Terminals::default();
        let id = terminals
            .open(&settings, &folder, 200, 30, move |id, told| {
                let _ = send.send((id, told));
            })
            .unwrap();
        terminals.write(id, b"echo it-works & cd\r\nexit\r\n").unwrap();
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
}
