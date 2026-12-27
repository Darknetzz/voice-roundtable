//! The files of a conversation's projects as the user works on them in the window: listed a
//! folder at a time, read, written, created, renamed and deleted. Every path goes through one
//! check, `guard`, built on `project::inside`, and every operation through one policy,
//! `allowed`: the user may do all of it, a seat may only look (it reads through `project.rs`
//! today). Also watches the projects' folders, so the window shows what changed on disk.

#[cfg(feature = "desk")]
mod watch;

#[cfg(feature = "desk")]
pub use watch::{Changes, REPO, Watch, watch};

use crate::attach;
use crate::project::{self, Project};
use crate::turns::Who;
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Files bigger than this are not opened.
const MAX_OPENED: u64 = 2_000_000;
/// Files bigger than this open read-only.
const MAX_EDITED: u64 = 512_000;

/// Who asks for something to be done to a project's files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    User,
    /// A seat of the conversation. None asks yet: what it may do is decided here already.
    Seat(Who),
}

/// What is done to a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    List,
    Read,
    Write,
    Create,
    Rename,
    Delete,
    /// Git (`plugin::git`): put changes in the index or take them out, commit, push, fetch, pull.
    Stage,
    Commit,
    Push,
    Fetch,
    Pull,
    /// Diagnostics (`plugin::diagnostics`): run a project's compiler and linters, which run its code.
    Check,
    /// Memories (`plugin::memories`): add one, change it, delete it.
    Remember,
}

/// The one policy: the user may do anything in a project, a seat may only look.
pub(crate) fn allowed(actor: Actor, op: Op) -> Result<()> {
    match (actor, op) {
        (Actor::User, _) | (Actor::Seat(_), Op::List | Op::Read) => Ok(()),
        (Actor::Seat(who), _) => bail!("{} may not change a project's files", who.name()),
    }
}

/// A file or folder of a project that may be worked on.
struct Place {
    /// The project's folder, links followed.
    root: PathBuf,
    /// The file or folder. For `Rename` and `Delete` a link is named itself, not what it leads to.
    full: PathBuf,
}

/// The one check every path goes through: the project by its place in the conversation's list
/// and a path inside it. Refused: what the actor may not do, anything outside the folder (by
/// `..`, an absolute path or a link), anything `project::denied`, and for a seat what git
/// ignores. For `Create` the path must be free and its folder there; else it must exist.
fn guard(projects: &[Project], actor: Actor, op: Op, index: usize, path: &str) -> Result<Place> {
    allowed(actor, op)?;
    let project = projects.get(index).context("that project is gone")?;
    let path = path.trim().replace('\\', "/");
    let path = path.trim_matches('/');
    let shown = if path.is_empty() { project.name.as_str() } else { path };
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let place = match op {
        Op::Create => {
            named(name)?;
            let (root, folder) = project::inside(project, folder, shown)?;
            ensure!(folder.is_dir(), "{shown} is not in a folder");
            let full = folder.join(name);
            ensure!(full.symlink_metadata().is_err(), "there is already a {shown}");
            Place { root, full }
        }
        Op::Rename | Op::Delete => {
            // What a link leads to must be in the project too, though only the link is touched.
            let (root, led) = project::inside(project, path, shown)?;
            ensure!(led != root, "the project's own folder stays as it is");
            let (_, folder) = project::inside(project, folder, shown)?;
            Place { root, full: folder.join(name) }
        }
        Op::List
        | Op::Read
        | Op::Write
        | Op::Stage
        | Op::Commit
        | Op::Push
        | Op::Fetch
        | Op::Pull
        | Op::Check
        | Op::Remember => {
            let (root, full) = project::inside(project, path, shown)?;
            Place { root, full }
        }
    };
    if let Actor::Seat(_) = actor {
        let ignored = project::ignored(&place.root, &place.full, place.full.is_dir());
        ensure!(!ignored, "{shown} is ignored by git and may not be read");
    }
    Ok(place)
}

/// Whether a new file or folder may have this name: one name, not a path, that Windows takes
/// and that is not denied.
fn named(name: &str) -> Result<()> {
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1",
        "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    ensure!(!name.is_empty() && name != "." && name != "..", "it needs a name");
    ensure!(name.chars().count() <= 200, "that name is too long");
    ensure!(
        !name.chars().any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)),
        r#"a name may not hold \ / : * ? " < > |"#
    );
    ensure!(
        !name.ends_with(['.', ' ']) && !name.starts_with(' '),
        "a name may not start with a space or end in a space or dot"
    );
    let stem = name.split('.').next().unwrap_or(name).to_lowercase();
    ensure!(!RESERVED.contains(&stem.as_str()), "Windows keeps the name {name} for itself");
    ensure!(!project::denied(name), "{name} may not be made here");
    Ok(())
}

/// A path as programs outside expect it: without the `\\?\` that `canonicalize` puts first.
pub fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)),
    }
}

/// A file or folder in a listed folder.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// Git ignores it: the window draws it grey, and no seat reads it.
    pub ignored: bool,
}

/// What is in one folder of a project, folders first, each by name. What is denied, and a link
/// that leads out of the project, is left out.
pub fn list(projects: &[Project], actor: Actor, index: usize, path: &str) -> Result<Vec<Entry>> {
    let Place { root, full } = guard(projects, actor, Op::List, index, path)?;
    ensure!(full.is_dir(), "that is a file");
    let rules = project::Ignores::of(&root, &full);
    let mut entries: Vec<Entry> = std::fs::read_dir(&full)
        .context("listing the folder")?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if project::denied(&name) {
                return None;
            }
            let kind = entry.file_type().ok()?;
            let dir = if kind.is_symlink() {
                let led = entry.path().canonicalize().ok().filter(|led| led.starts_with(&root))?;
                led.is_dir()
            } else {
                kind.is_dir()
            };
            let ignored = rules.hold(&entry.path(), dir);
            (actor == Actor::User || !ignored).then_some(Entry { name, dir, ignored })
        })
        .collect();
    entries.sort_by_cached_key(|entry| (!entry.dir, entry.name.to_lowercase()));
    Ok(entries)
}

/// A file as the editor opens it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Opened {
    pub text: String,
    /// What the file was like when read: sent back with a save, to see whether it changed since.
    pub stamp: String,
    pub read_only: bool,
    /// Why it is read-only, to show.
    pub note: String,
}

/// When a file last changed and how long it is: two files with the same stamp are taken to be
/// the same.
fn stamp(file: &Path) -> Result<String> {
    let meta = file.metadata().context("looking at the file")?;
    let changed = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    Ok(format!("{}-{}", changed.map_or(0, |at| at.as_nanos()), meta.len()))
}

/// Just the stamp of a file, for the window to see whether one it has open changed on disk.
pub fn stamp_of(projects: &[Project], actor: Actor, index: usize, path: &str) -> Result<String> {
    stamp(&guard(projects, actor, Op::Read, index, path)?.full)
}

/// The text of a file. A big file or one that is not UTF-8 opens read-only; a very big one or
/// one that is not text does not open.
pub fn read(projects: &[Project], actor: Actor, index: usize, path: &str) -> Result<Opened> {
    let Place { full, .. } = guard(projects, actor, Op::Read, index, path)?;
    ensure!(full.is_file(), "that is a folder");
    let size = full.metadata().context("looking at the file")?.len();
    ensure!(size <= MAX_OPENED, "too big to open here: {:.1} MB", size as f64 / 1e6);
    let stamp = stamp(&full)?;
    let bytes = std::fs::read(&full).context("reading the file")?;
    ensure!(!bytes.contains(&0), "not a text file");
    let (text, note) = match String::from_utf8(bytes) {
        Ok(text) if size > MAX_EDITED => (text, "Large file: read-only"),
        Ok(text) => (text, ""),
        Err(not) => (String::from_utf8_lossy(not.as_bytes()).into_owned(), "Not UTF-8: read-only"),
    };
    Ok(Opened { text, stamp, read_only: !note.is_empty(), note: note.into() })
}

/// A picture in a project, for a preview to draw: its type and its bytes. Told by what is in it,
/// never by its name, so nothing else is handed out as one.
pub fn picture(projects: &[Project], actor: Actor, index: usize, path: &str) -> Result<(&'static str, Vec<u8>)> {
    let Place { full, .. } = guard(projects, actor, Op::Read, index, path)?;
    ensure!(full.is_file(), "that is a folder");
    let size = full.metadata().context("looking at the file")?.len();
    ensure!(size <= attach::MAX_IMAGE_BYTES as u64, "too big to show: {}", attach::size(size));
    let bytes = std::fs::read(&full).context("reading the file")?;
    match attach::kind_of(&bytes) {
        Some(attach::Kind::Image(kind)) => Ok((kind, bytes)),
        Some(attach::Kind::Text) if attach::is_svg(&bytes) => Ok(("image/svg+xml", bytes)),
        _ => bail!("not a picture"),
    }
}

/// How a save went.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase", tag = "how", content = "stamp")]
pub enum Saved {
    /// Written: the file's new stamp.
    Done(String),
    /// Not written: the file changed on disk since it was read.
    Changed,
}

/// Write a file's text. With `since`, the stamp it was read with, it is only written if the
/// file is still as it was then, unless `force`.
pub fn write(
    projects: &[Project],
    actor: Actor,
    index: usize,
    path: &str,
    text: &str,
    since: Option<&str>,
    force: bool,
) -> Result<Saved> {
    let Place { root, full } = guard(projects, actor, Op::Write, index, path)?;
    ensure!(full != root && full.is_file(), "that is a folder");
    if !force && since.is_some_and(|since| stamp(&full).is_ok_and(|now| now != since)) {
        return Ok(Saved::Changed);
    }
    std::fs::write(&full, text).context("writing the file")?;
    Ok(Saved::Done(stamp(&full)?))
}

/// Make an empty file or a folder.
pub fn create(projects: &[Project], actor: Actor, index: usize, path: &str, dir: bool) -> Result<()> {
    let Place { full, .. } = guard(projects, actor, Op::Create, index, path)?;
    if dir {
        std::fs::create_dir(&full).context("making the folder")
    } else {
        std::fs::OpenOptions::new().write(true).create_new(true).open(&full).map(drop).context("making the file")
    }
}

/// Give a file or folder another name or place, in the same project.
pub fn rename(projects: &[Project], actor: Actor, index: usize, from: &str, to: &str) -> Result<()> {
    let from = guard(projects, actor, Op::Rename, index, from)?;
    let to = guard(projects, actor, Op::Create, index, to)?;
    ensure!(!to.full.starts_with(&from.full), "a folder cannot go into itself");
    std::fs::rename(&from.full, &to.full).context("renaming")
}

/// Move a file or folder to the recycle bin.
pub fn delete(projects: &[Project], actor: Actor, index: usize, path: &str) -> Result<()> {
    let Place { full, .. } = guard(projects, actor, Op::Delete, index, path)?;
    recycle(&full)
}

/// To the recycle bin. A build without one deletes nothing: it could not be brought back.
pub(crate) fn recycle(full: &Path) -> Result<()> {
    #[cfg(feature = "desk")]
    return trash::delete(plain(full))
        .map_err(|e| anyhow::anyhow!("not moved to the {}: {e}", if cfg!(windows) { "recycle bin" } else { "trash" }));
    #[cfg(not(feature = "desk"))]
    bail!("{} was not deleted: there is no recycle bin here", plain(full).display())
}

/// A folder of a project, for a terminal to start in.
pub fn folder(projects: &[Project], actor: Actor, index: usize, path: &str) -> Result<PathBuf> {
    let Place { full, .. } = guard(projects, actor, Op::List, index, path)?;
    ensure!(full.is_dir(), "that is a file");
    Ok(plain(&full))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: Actor = Actor::User;

    fn seat() -> Actor {
        Actor::Seat(Who::new("Claude"))
    }

    /// A project `app` in a folder of its own, with a file outside it.
    fn folder_of() -> (PathBuf, Vec<Project>) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("roundtable-workspace-{}-{n}", std::process::id()));
        let root = base.join("app");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(root.join("target/out.txt"), "built").unwrap();
        std::fs::write(root.join(".env"), "KEY=1").unwrap();
        std::fs::write(base.join("outside.txt"), "outside").unwrap();
        (base, vec![Project::new("app", &root)])
    }

    #[test]
    fn a_folder_is_listed_without_what_is_denied() {
        let (base, projects) = folder_of();
        let names = |actor, path: &str| -> Vec<(String, bool, bool)> {
            list(&projects, actor, 0, path).unwrap().into_iter().map(|e| (e.name, e.dir, e.ignored)).collect()
        };
        assert_eq!(
            names(USER, ""),
            [("src".into(), true, false), ("target".into(), true, true), (".gitignore".into(), false, false)]
        );
        assert_eq!(names(USER, "target"), [("out.txt".into(), false, true)]);
        assert_eq!(names(seat(), "").len(), 2);
        assert!(list(&projects, seat(), 0, "target").is_err());
        assert!(list(&projects, USER, 0, ".git").is_err());
        assert!(list(&projects, USER, 1, "").is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn nothing_outside_the_project_or_denied_is_touched() {
        let (base, projects) = folder_of();
        for path in
            ["../outside.txt", "src/../../outside.txt", "/etc/passwd", "C:/Windows/win.ini", ".env", ".git/config"]
        {
            assert!(read(&projects, USER, 0, path).is_err(), "{path}");
            assert!(write(&projects, USER, 0, path, "x", None, true).is_err(), "{path}");
            assert!(delete(&projects, USER, 0, path).is_err(), "{path}");
            assert!(rename(&projects, USER, 0, path, "taken.txt").is_err(), "{path}");
        }
        for path in ["../new.txt", "src/../../new.txt", "C:/new.txt", ".env.local", "src/id_rsa", "nowhere/new.txt"] {
            assert!(create(&projects, USER, 0, path, false).is_err(), "{path}");
            assert!(rename(&projects, USER, 0, "src/main.rs", path).is_err(), "{path}");
        }
        for name in ["", "..", "a:b", "con", "NUL.txt", "end.", "what?"] {
            assert!(named(name).is_err(), "{name}");
        }
        assert!(delete(&projects, USER, 0, "").is_err());
        assert!(base.join("outside.txt").is_file() && base.join("app/src/main.rs").is_file());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_link_out_of_the_project_is_not_followed() {
        let (base, projects) = folder_of();
        let link = base.join("app/out");
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(&base, &link);
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(&base, &link);
        // Windows lets only some accounts make links: nothing to check without one.
        if made.is_ok() {
            assert!(read(&projects, USER, 0, "out/outside.txt").is_err());
            assert!(create(&projects, USER, 0, "out/new.txt", false).is_err());
            assert!(delete(&projects, USER, 0, "out").is_err());
            assert!(list(&projects, USER, 0, "").unwrap().iter().all(|entry| entry.name != "out"));
            assert!(!base.join("new.txt").exists());
            let _ = std::fs::remove_dir(&link);
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_seat_may_look_and_not_change() {
        let (base, projects) = folder_of();
        assert_eq!(read(&projects, seat(), 0, "src/main.rs").unwrap().text, "fn main() {}\n");
        assert!(read(&projects, seat(), 0, "target/out.txt").is_err());
        assert!(write(&projects, seat(), 0, "src/main.rs", "x", None, true).is_err());
        assert!(create(&projects, seat(), 0, "src/new.rs", false).is_err());
        assert!(rename(&projects, seat(), 0, "src/main.rs", "src/lib.rs").is_err());
        assert!(delete(&projects, seat(), 0, "src/main.rs").is_err());
        assert_eq!(std::fs::read_to_string(base.join("app/src/main.rs")).unwrap(), "fn main() {}\n");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_user_makes_writes_and_renames_files() {
        let (base, projects) = folder_of();
        create(&projects, USER, 0, "src/deep", true).unwrap();
        create(&projects, USER, 0, "src/deep/new.rs", false).unwrap();
        assert!(create(&projects, USER, 0, "src/deep/new.rs", false).is_err());
        // What git ignores is the user's to work on all the same.
        create(&projects, USER, 0, "target/note.txt", false).unwrap();
        let opened = read(&projects, USER, 0, "src/deep/new.rs").unwrap();
        assert!(opened.text.is_empty() && !opened.read_only);
        let saved = write(&projects, USER, 0, "src/deep/new.rs", "one\r\n", Some(&opened.stamp), false).unwrap();
        let Saved::Done(stamp) = saved else { panic!("not saved") };
        assert_eq!(stamp_of(&projects, USER, 0, "src/deep/new.rs").unwrap(), stamp);
        // Changed by something else since: not written over unless told to.
        std::fs::write(base.join("app/src/deep/new.rs"), "somebody else's").unwrap();
        let again = |force| write(&projects, USER, 0, "src/deep/new.rs", "two", Some(&stamp), force).unwrap();
        assert_eq!(again(false), Saved::Changed);
        assert!(matches!(again(true), Saved::Done(_)));
        rename(&projects, USER, 0, "src/deep", "src/moved").unwrap();
        assert!(rename(&projects, USER, 0, "src", "src/moved/src").is_err());
        assert_eq!(std::fs::read_to_string(base.join("app/src/moved/new.rs")).unwrap(), "two");
        assert!(write(&projects, USER, 0, "src", "x", None, true).is_err());
        assert_eq!(
            folder(&projects, USER, 0, "src/moved").unwrap(),
            plain(&base.join("app/src/moved").canonicalize().unwrap())
        );
        assert!(folder(&projects, USER, 0, "src/main.rs").is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn what_is_not_text_or_too_big_is_not_edited() {
        let (base, projects) = folder_of();
        std::fs::write(base.join("app/picture.bin"), [1, 0, 2]).unwrap();
        std::fs::write(base.join("app/latin.txt"), [b'a', 0xE6, b'b']).unwrap();
        std::fs::write(base.join("app/long.txt"), "x".repeat(MAX_EDITED as usize + 1)).unwrap();
        std::fs::write(base.join("app/huge.txt"), "x".repeat(MAX_OPENED as usize + 1)).unwrap();
        assert!(read(&projects, USER, 0, "picture.bin").is_err() && read(&projects, USER, 0, "huge.txt").is_err());
        assert!(read(&projects, USER, 0, "latin.txt").unwrap().read_only);
        assert_eq!(read(&projects, USER, 0, "long.txt").unwrap().note, "Large file: read-only");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn only_pictures_in_the_project_are_shown_as_such() {
        let (base, projects) = folder_of();
        let png = b"\x89PNG\r\n\x1a\nrest";
        for name in ["app/a.png", "app/.git/a.png", "outside.png"] {
            std::fs::write(base.join(name), png).unwrap();
        }
        std::fs::write(base.join("app/b.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        std::fs::write(base.join("app/text.png"), "not one").unwrap();
        let mut big = png.to_vec();
        big.resize(attach::MAX_IMAGE_BYTES + 1, 0);
        std::fs::write(base.join("app/big.png"), big).unwrap();
        let shown = |path: &str| picture(&projects, USER, 0, path);
        assert_eq!(shown("a.png").unwrap(), ("image/png", png.to_vec()));
        assert_eq!(shown("b.svg").unwrap().0, "image/svg+xml");
        for path in ["text.png", "big.png", ".git/a.png", ".env", "../outside.png", "src", "none.png"] {
            assert!(shown(path).is_err(), "{path}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}
