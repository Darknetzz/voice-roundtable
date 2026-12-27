//! The watch on the projects' folders.

use super::plain;
use crate::project::{self, Project};
use anyhow::Result;
use notify::Watcher;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// How long changes on disk are gathered before the window is told.
const SETTLE: Duration = Duration::from_millis(200);

/// The folders of the projects that something changed in: each project by its place in the
/// list, with the folder's path inside it (empty for the project's own folder).
pub type Changes = Vec<(usize, String)>;

/// A watch on the projects' folders. Dropped, it ends.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    /// The projects' folders that could not be watched, each with why.
    pub missed: Vec<(PathBuf, String)>,
}

/// What `Changes` names for a project whose git repository moved on (`.git/HEAD`, `index` or
/// `refs`): a commit, a checkout. No folder of the tree is called that, since `.git` is denied.
pub const REPO: &str = ".git";

/// The project a changed path is in and the folder inside it that holds it. None for what is
/// denied, `.git` above all: the window never hears of those, but for `REPO`.
fn changed_in(roots: &[PathBuf], path: &Path) -> Option<(usize, String)> {
    let (index, inside) = roots.iter().enumerate().find_map(|(i, root)| Some((i, path.strip_prefix(root).ok()?)))?;
    let mut parts = inside.components().map(|part| part.as_os_str().to_string_lossy());
    if parts.next().as_deref() == Some(REPO) && matches!(parts.next().as_deref(), Some("HEAD" | "index" | "refs")) {
        return Some((index, REPO.into()));
    }
    if inside.components().any(|part| project::denied(&part.as_os_str().to_string_lossy())) {
        return None;
    }
    let folder = inside.parent().unwrap_or(Path::new(""));
    Some((index, folder.to_string_lossy().replace('\\', "/")))
}

/// Watch the projects' folders and tell `changed` which folders something changed in, a
/// moment after it did. A project whose folder cannot be watched is left out and named in
/// `Watch::missed`.
pub fn watch(projects: &[Project], changed: impl Fn(Changes) + Send + 'static) -> Result<Watch> {
    let roots: Vec<PathBuf> =
        projects.iter().map(|p| p.path.canonicalize().map_or_else(|_| p.path.clone(), |root| plain(&root))).collect();
    let (send, heard) = mpsc::channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !event.kind.is_access()
        {
            for path in event.paths {
                let _ = send.send(path);
            }
        }
    })?;
    let mut missed = Vec::new();
    for root in &roots {
        if let Err(e) = watcher.watch(root, notify::RecursiveMode::Recursive) {
            missed.push((root.clone(), e.to_string()));
        }
    }
    // Ends when the watcher, and with it the sender, is dropped.
    std::thread::spawn(move || {
        while let Ok(first) = heard.recv() {
            let mut folders: BTreeSet<(usize, String)> = changed_in(&roots, &first).into_iter().collect();
            let until = std::time::Instant::now() + SETTLE;
            loop {
                match heard.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) {
                    Ok(path) => folders.extend(changed_in(&roots, &path)),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            if !folders.is_empty() {
                changed(folders.into_iter().collect());
            }
        }
    });
    Ok(Watch { _watcher: watcher, missed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_told_by_its_folder() {
        // As this system writes them.
        let here = |path: &str| {
            PathBuf::from(if cfg!(windows) { path.to_string() } else { path.replace("C:", "").replace('\\', "/") })
        };
        let roots = [here(r"C:\one"), here(r"C:\two")];
        let at = |path: &str| changed_in(&roots, &here(path));
        assert_eq!(at(r"C:\two\src\deep\main.rs"), Some((1, "src/deep".into())));
        assert_eq!(at(r"C:\one\README.md"), Some((0, String::new())));
        assert_eq!(at(r"C:\one\.git\index.lock"), None);
        assert_eq!(at(r"C:\one\.git\objects\ab\cdef"), None);
        assert_eq!(at(r"C:\one\.git\index"), Some((0, REPO.into())));
        assert_eq!(at(r"C:\two\.git\refs\heads\main"), Some((1, REPO.into())));
        assert_eq!(at(r"C:\one\.env"), None);
        assert_eq!(at(r"C:\three\x"), None);
        assert_eq!(plain(Path::new(r"\\?\C:\one")), Path::new(r"C:\one"));
        assert_eq!(plain(Path::new(r"\\?\UNC\server\share\x")), Path::new(r"\\server\share\x"));
    }
}
