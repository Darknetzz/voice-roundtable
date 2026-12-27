//! Through Windows' own toasts.

use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tauri_winrt_notification::Toast;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const LOGO: &[u8] = include_bytes!("../../../assets/logo.png");

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
}

/// The window in front is one of the app's, be it a dialog.
pub fn in_front(_: &AppHandle) -> bool {
    let mut process = 0;
    // SAFETY: both take any window, also none, and write only to `process`.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Show one, and call `clicked` when it is clicked.
pub fn send(app: &AppHandle, title: &str, what: &str, clicked: impl Fn() + Send + 'static) -> anyhow::Result<()> {
    let toast = Toast::new(&app.config().identifier).title(title).text1(what).sound(None);
    let clicked = move |_| {
        clicked();
        Ok(())
    };
    Ok(toast.on_activated(clicked).show()?)
}

/// Windows shows notifications only of apps it knows, by a name and picture that an installer would
/// have written. This app has none, so it does.
pub fn introduce(app: &AppHandle) -> anyhow::Result<()> {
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
