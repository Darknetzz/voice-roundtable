//! What the user's login shell has in its environment. On Linux an app started from the desktop's menu lacks what
//! `.bashrc` and the like set: the folders a seat's CLI is in, and the variables that hold keys. Elsewhere, and on
//! a phone, there is nothing to ask.

use std::collections::HashMap;
use std::sync::OnceLock;

/// One of its variables. The shell is asked once, the first time.
pub fn var(name: &str) -> Option<String> {
    static VARS: OnceLock<HashMap<String, String>> = OnceLock::new();
    VARS.get_or_init(asked).get(name).filter(|value| !value.is_empty()).cloned()
}

/// Add the shell's folders to this process' own `PATH`, unless a terminal started it, which has them. Called first
/// in `main`, while there is one thread.
#[cfg(target_os = "linux")]
pub fn adopt_path() {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() || std::io::stderr().is_terminal() {
        return;
    }
    let own = std::env::var("PATH").unwrap_or_default();
    if let Some(path) = var("PATH").map(|login| joined(&own, &login)).filter(|path| *path != own) {
        // SAFETY: no other thread is there yet to read the environment meanwhile.
        unsafe { std::env::set_var("PATH", path) };
    }
}

#[cfg(not(target_os = "linux"))]
pub fn adopt_path() {}

/// The folders of `own`, then those only `more` has.
#[cfg(any(target_os = "linux", test))]
fn joined(own: &str, more: &str) -> String {
    let mut all: Vec<&str> = own.split(':').filter(|folder| !folder.is_empty()).collect();
    for folder in more.split(':').filter(|folder| !folder.is_empty()) {
        if !all.contains(&folder) {
            all.push(folder);
        }
    }
    all.join(":")
}

/// What `env -0` printed between the marks: a shell's own files may print before the first.
#[cfg(any(target_os = "linux", test))]
fn read(printed: &str) -> HashMap<String, String> {
    let Some((vars, _)) = printed.split_once(MARK).and_then(|(_, rest)| rest.split_once(MARK)) else {
        return HashMap::new();
    };
    vars.split('\0').filter_map(|line| line.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
}

#[cfg(any(target_os = "linux", test))]
const MARK: &str = "--roundtable-env--";

#[cfg(target_os = "linux")]
fn asked() -> HashMap<String, String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
    // In a session of its own: an interactive shell would stop at the terminal of another.
    let mut command = crate::backend::quiet(std::path::Path::new("setsid"));
    command.arg(shell).args(["-ilc", &script()]);
    told(command, std::time::Duration::from_secs(5))
}

#[cfg(target_os = "linux")]
fn script() -> String {
    format!("printf %s {MARK}; env -0; printf %s {MARK}")
}

/// What `command` prints between the marks, or nothing once `limit` has passed. Not read to its end: what a shell's
/// files leave running in the background holds that open for as long as it runs.
#[cfg(target_os = "linux")]
fn told(mut command: std::process::Command, limit: std::time::Duration) -> HashMap<String, String> {
    use std::io::Read;
    use std::process::Stdio;
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return HashMap::new() };
    let (send, heard) = std::sync::mpsc::channel();
    if let Some(mut out) = child.stdout.take() {
        std::thread::spawn(move || {
            let (mut bytes, mut chunk) = (Vec::new(), [0u8; 8192]);
            while let Ok(n @ 1..) = out.read(&mut chunk) {
                bytes.extend_from_slice(&chunk[..n]);
                let vars = read(&String::from_utf8_lossy(&bytes));
                if !vars.is_empty() {
                    let _ = send.send(vars);
                    break;
                }
            }
        });
    }
    let vars = heard.recv_timeout(limit).unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    vars
}

#[cfg(not(target_os = "linux"))]
fn asked() -> HashMap<String, String> {
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_the_shell_come_after_ones_own_and_once() {
        assert_eq!(
            joined("/usr/bin:/bin", "/home/a/.local/bin:/bin::/opt/x"),
            "/usr/bin:/bin:/home/a/.local/bin:/opt/x"
        );
        assert_eq!(joined("", "/bin"), "/bin");
    }

    #[test]
    fn what_a_shell_prints_before_is_passed_over() {
        let vars = read(&format!("Welcome=back\n{MARK}PATH=/bin\0KEY=a=b\nc\0{MARK}bye=1\0"));
        assert_eq!(vars.len(), 2);
        assert_eq!((vars["PATH"].as_str(), vars["KEY"].as_str()), ("/bin", "a=b\nc"));
        assert!(read("no mark").is_empty() && read(&format!("{MARK}PATH=/bi")).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_shell_is_asked() {
        assert!(var("PATH").is_some_and(|path| path.contains("/bin")));
        assert_eq!(var("ROUNDTABLE_NOT_SET"), None);
    }

    /// As from a `.bashrc` that starts something of its own.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_is_left_running_is_not_waited_for() {
        use std::time::{Duration, Instant};
        let started = Instant::now();
        let mut command = std::process::Command::new("sh");
        command.args(["-c", &format!("sleep 8 & {}", script())]);
        assert!(told(command, Duration::from_secs(5)).contains_key("PATH"));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
