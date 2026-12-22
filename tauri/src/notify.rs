//! Windows' own notifications of what `roundtable::news` finds, while no window of the app has the
//! focus. Sent from here alone: the page has no part in them.

use crate::show;
use roundtable::news::News;
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};
use tauri_winrt_notification::Toast;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const LOGO: &[u8] = include_bytes!("../../assets/logo.png");

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
}

/// The window in front is one of the app's, be it a dialog.
fn in_front() -> bool {
    let mut process = 0;
    // SAFETY: both take any window, also none, and write only to `process`.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Tell of these, unless the user is at one of the app's windows.
pub fn tell(app: &AppHandle, news: Vec<News>) {
    if news.is_empty() || in_front() {
        return;
    }
    static KNOWN: OnceLock<()> = OnceLock::new();
    KNOWN.get_or_init(|| {
        if let Err(e) = introduce(app) {
            eprintln!("notifications: {e:#}");
        }
    });
    for News { id, title, what, .. } in news {
        let app = app.clone();
        let toast = Toast::new(&app.config().identifier).title(&title).text1(&what.told()).sound(None);
        // On a thread of its own: Windows waits for the answer, and a window takes a while to make.
        let clicked = move |_| {
            let app = app.clone();
            std::thread::spawn(move || id.map(|id| show(&app, Some(id))));
            Ok(())
        };
        if let Err(e) = toast.on_activated(clicked).show() {
            eprintln!("notifications: {e}");
        }
    }
}

/// Windows shows notifications only of apps it knows, by a name and picture that an installer would
/// have written. This app has none, so it does.
fn introduce(app: &AppHandle) -> anyhow::Result<()> {
    let folder: PathBuf = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&folder)?;
    let logo = folder.join("logo.png");
    if std::fs::read(&logo).ok().as_deref() != Some(LOGO) {
        std::fs::write(&logo, LOGO)?;
    }
    let path = format!(r"Software\Classes\AppUserModelId\{}", app.config().identifier);
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
    key.set_value("DisplayName", &"Voice Roundtable")?;
    key.set_value("IconUri", &logo.as_os_str())?;
    Ok(())
}
