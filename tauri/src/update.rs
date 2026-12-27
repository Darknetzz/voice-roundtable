//! Updates as the window shows them: when the app looks for one, how far a download is, and the
//! restart into it. The work is `roundtable::update`'s; the page names no version, address or file.

use crate::workspace::Unsaved;
use crate::{Call, locked};
use roundtable::backend::own_exe;
use roundtable::terminal::Terminals;
use roundtable::update::{self, Release};
use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

/// How often the app looks by itself, and how often it sees whether it is time.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const LOOK: Duration = Duration::from_secs(60 * 60);

/// What the page is told, as an `update` event and by `update_status`.
#[derive(Clone, Default, Serialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub enum Status {
    #[default]
    Idle,
    Checking,
    /// This is the newest version.
    Newest,
    /// `unasked` when the app found it by itself: the page says so once.
    Found {
        version: String,
        notes: String,
        unasked: bool,
    },
    Downloading {
        version: String,
        percent: u32,
    },
    /// In place of the exe: the next start is the new version.
    Ready {
        version: String,
    },
    Failed {
        why: String,
    },
}

#[derive(Default)]
pub struct Updates(Mutex<Held>);

#[derive(Default)]
struct Held {
    status: Status,
    /// What was found, to be downloaded.
    release: Option<Release>,
}

/// Every window shows the same.
fn tell(app: &AppHandle, status: Status) {
    locked(&app.state::<Updates>().0).status = status.clone();
    let _ = app.emit("update", status);
}

/// Look for a newer version. False if GitHub could not be asked, which the page is told only if
/// the user asked. Nothing while a check or download runs, or once an update waits for the restart.
fn look(app: &AppHandle, unasked: bool) -> bool {
    let was = {
        let updates = app.state::<Updates>();
        let mut held = locked(&updates.0);
        if matches!(held.status, Status::Checking | Status::Downloading { .. } | Status::Ready { .. }) {
            return true;
        }
        std::mem::replace(&mut held.status, Status::Checking)
    };
    tell(app, Status::Checking);
    // Asked again if the setting changed meanwhile: what the other one finds is not told.
    let channel = || locked(&app.state::<Call>().engine).config.update_channel;
    let found = loop {
        let asked = channel();
        let found = update::check(asked);
        if channel() == asked {
            break found;
        }
    };
    let done = found.is_ok();
    let status = match found {
        Ok(Some(release)) => {
            let status = Status::Found { version: release.version.clone(), notes: release.notes.clone(), unasked };
            locked(&app.state::<Updates>().0).release = Some(release);
            status
        }
        Ok(None) => Status::Newest,
        Err(_) if unasked => was,
        Err(e) => Status::Failed { why: format!("{e:#}") },
    };
    tell(app, status);
    done
}

/// Other versions are wanted now: what was found is forgotten, and looked for again where the app
/// looks by itself. A download goes on, and an update in place stays.
pub fn changed(app: &AppHandle) {
    {
        let updates = app.state::<Updates>();
        let mut held = locked(&updates.0);
        if matches!(held.status, Status::Checking | Status::Downloading { .. } | Status::Ready { .. }) {
            return;
        }
        held.release = None;
    }
    tell(app, Status::Idle);
    let app = app.clone();
    std::thread::spawn(move || {
        let on = locked(&app.state::<Call>().engine).config.check_updates;
        if on {
            look(&app, true);
        }
    });
}

/// Clear away what the last update left, then look for the next one at start and once a day, while
/// the setting is on.
pub fn follow(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Ok(exe) = own_exe() {
            // The version before may still be closing.
            for _ in 0..10 {
                if update::tidy(&exe) {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        let mut last: Option<Instant> = None;
        loop {
            let on = locked(&app.state::<Call>().engine).config.check_updates;
            if on && last.is_none_or(|last| last.elapsed() >= EVERY) && look(&app, true) {
                last = Some(Instant::now());
            }
            std::thread::sleep(LOOK);
        }
    });
}

#[tauri::command]
pub fn update_status(updates: State<Updates>) -> Status {
    locked(&updates.0).status.clone()
}

#[tauri::command(async)]
pub fn update_check(app: AppHandle) {
    look(&app, false);
}

/// Download the version that was found and put it in place of the exe. The app runs on as it is
/// until it is started again.
#[tauri::command(async)]
pub fn update_install(app: AppHandle) {
    let release = {
        let updates = app.state::<Updates>();
        let mut held = locked(&updates.0);
        if !matches!(held.status, Status::Found { .. }) {
            return;
        }
        let Some(release) = held.release.clone() else { return };
        held.status = Status::Downloading { version: release.version.clone(), percent: 0 };
        release
    };
    let version = &release.version;
    let far = |percent| tell(&app, Status::Downloading { version: version.clone(), percent });
    far(0);
    let done = own_exe()
        .map_err(Into::into)
        .and_then(|exe| update::download(&release, &exe, far).and_then(|()| update::swap(&exe)));
    let status = match done {
        Ok(()) => Status::Ready { version: version.clone() },
        Err(e) => Status::Failed { why: format!("{e:#}") },
    };
    tell(&app, status);
}

/// Start again, as the new version. Without `sure`, only if nothing is lost by it: else what would
/// be is given back, for the page to ask about. `typed`: the page has text that was not sent.
#[tauri::command(async)]
pub fn update_restart(
    window: WebviewWindow,
    call: State<'_, Call>,
    typed: bool,
    sure: bool,
) -> Result<Vec<String>, String> {
    let app = window.app_handle();
    if !matches!(locked(&app.state::<Updates>().0).status, Status::Ready { .. }) {
        return Err("no update is waiting".into());
    }
    if locked(&app.state::<Unsaved>().0).values().any(|files| *files > 0) {
        return Err("Files in the editor have changes that are not saved: save or close them first".into());
    }
    let mut lost: Vec<String> = Vec::new();
    {
        let engine = locked(&call.engine);
        if engine.live() {
            lost.push("The call ends.".into());
        }
        if engine.busy() {
            lost.push("Replies and tasks in progress stop.".into());
        }
    }
    match app.state::<Terminals>().count() {
        0 => {}
        1 => lost.push("The open terminal closes.".into()),
        n => lost.push(format!("The {n} open terminals close.")),
    }
    if typed {
        lost.push("What you typed and did not send is lost.".into());
    }
    if app.webview_windows().len() > 1 {
        lost.push("The other windows close, with what is typed there.".into());
    }
    if sure || lost.is_empty() {
        app.request_restart();
        return Ok(Vec::new());
    }
    Ok(lost)
}
