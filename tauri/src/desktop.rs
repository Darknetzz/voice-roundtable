//! How a Linux desktop knows the app: by an entry in the user's own applications folder, which an installer would
//! have written. This app has none, so it does. Notifications and hotkeys go by it, and so do the app's place in the
//! menu and its icon in the dock.

use anyhow::Context;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const LOGO: &[u8] = include_bytes!("../../assets/logo.png");

/// What the desktop knows the windows by. The entry says the same, or they have no icon under Wayland.
const NAME: &str = "roundtable";

/// Name the program, before there is a window: GTK takes the name of the file it runs from otherwise, which is
/// another in a download.
pub fn name() {
    glib::set_prgname(Some(NAME));
}

/// The app's icon as a file.
pub fn logo(app: &AppHandle) -> anyhow::Result<PathBuf> {
    let folder = app.path().app_local_data_dir()?;
    let logo = folder.join("logo.png");
    if fs::read(&logo).ok().as_deref() != Some(LOGO) {
        fs::create_dir_all(&folder)?;
        fs::write(&logo, LOGO)?;
    }
    Ok(logo)
}

/// Write the entry, unless there is one for a program that is still there: that may be another copy of the app, or
/// hold what the user made of it.
pub fn introduce(app: &AppHandle) -> anyhow::Result<()> {
    let folder = app.path().data_dir()?.join("applications");
    let entry = folder.join(format!("{}.desktop", app.config().identifier));
    let there = fs::read_to_string(&entry).ok().and_then(|text| program(&text));
    if there.is_some_and(|exe| exe.is_relative() || exe.is_file()) {
        return Ok(());
    }
    let exe = roundtable::backend::own_exe()?;
    fs::create_dir_all(&folder)?;
    fs::write(&entry, written(&exe, &logo(app)?)).with_context(|| format!("writing {}", entry.display()))
}

fn written(exe: &Path, logo: &Path) -> String {
    // Quoted as the specification has it; a value has its backslashes doubled once more, and % begins a field.
    let mut quoted = String::new();
    for c in exe.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str(r"\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    let logo = logo.display();
    format!(
        "[Desktop Entry]\nType=Application\nName=Voice Roundtable\nComment=Talk with several AI models at one table\n\
         Exec=\"{quoted}\"\nIcon={logo}\nTerminal=false\nCategories=Network;Chat;\nStartupWMClass={NAME}\n"
    )
}

/// The program an entry starts: `written` read back. None where it is written in another way.
fn program(entry: &str) -> Option<PathBuf> {
    let exec = entry.lines().find_map(|line| line.strip_prefix("Exec="))?.trim();
    let exec = exec.replace(r"\\", r"\").replace("%%", "%");
    let Some(quoted) = exec.strip_prefix('"') else {
        return exec.split_whitespace().next().map(PathBuf::from);
    };
    let (mut exe, mut chars) = (String::new(), quoted.chars());
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(exe.into()),
            '\\' => exe.extend(chars.next()),
            c => exe.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_names_its_program() {
        for exe in ["/opt/roundtable", "/home/a b/100% \"mine\"/$x/roundtable", r"/odd\name/roundtable"] {
            let entry = written(Path::new(exe), Path::new("/tmp/logo.png"));
            assert_eq!(program(&entry).as_deref(), Some(Path::new(exe)), "{entry}");
        }
        assert_eq!(program("[Desktop Entry]\nExec=/usr/bin/app %u\n"), Some("/usr/bin/app".into()));
        assert_eq!(program("[Desktop Entry]\n"), None);
    }
}
