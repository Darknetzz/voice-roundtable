//! Commands that export and import conversations and backups.

use crate::{Call, dialog, locked, said};
use roundtable::attach;
use roundtable::backup::{self, Export, Held, Parts};
use roundtable::history::{self, Format};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

/// Show what was exported in Explorer, or say in the window why it was not.
fn exported(window: &WebviewWindow, done: anyhow::Result<PathBuf>) {
    match done {
        Ok(path) => drop(window.opener().reveal_item_in_dir(path)),
        Err(e) => window.state::<Call>().with(window, |engine| engine.here.turns.note(&format!("Not exported: {e:#}"))),
    }
}

/// The Downloads folder, where exports go when they do not ask.
fn downloads(app: &AppHandle) -> anyhow::Result<PathBuf> {
    app.path().download_dir().map_err(|_| anyhow::anyhow!("no Downloads folder"))
}

/// Save a conversation to a file you pick, or to Downloads. Not on the main thread: the dialog waits.
#[tauri::command(async)]
pub fn export_conversation(window: WebviewWindow, id: u64, format: Format) {
    let call = window.state::<Call>();
    let (folder, name, me, ask) = {
        let engine = call.lock(&window);
        let listed = engine.history.iter().find(|s| s.id == id);
        let name = listed.map(|s| history::export_name(s, format));
        (engine.folder(), name, engine.here.turns.me().to_owned(), engine.config.ask_where)
    };
    let Some(name) = name else { return };
    if !ask {
        let to = downloads(window.app_handle()).map(|dir| attach::untaken(&dir, &name));
        return exported(&window, to.and_then(|to| history::export(&folder, id, &to, format, &me).map(|()| to)));
    }
    let picked = dialog(&window).set_file_name(name).add_filter(format.label(), &[format.ext()]).save_file();
    if let Some(to) = picked {
        exported(&window, history::export(&folder, id, &to, format, &me).map(|()| to));
    }
}

/// A conversation as it is exported, for the page to put on the clipboard.
#[tauri::command]
pub fn export_text(window: WebviewWindow, call: State<Call>, id: u64, format: Format) -> Result<String, String> {
    let engine = call.lock(&window);
    said(history::export_text(&engine.folder(), id, format, engine.here.turns.me()))
}

/// Save every conversation into a folder or a zip file you pick, or into a new one in
/// Downloads, one file each. With more than conversations picked, everything goes into one
/// backup zip. `ask` and `zip` come from the settings window, which may not have saved them yet.
#[tauri::command(async)]
pub fn export_all(window: WebviewWindow, format: Format, ask: bool, zip: bool, parts: Parts) {
    let call = window.state::<Call>();
    let (folder, me, config) = {
        let engine = call.lock(&window);
        (engine.folder(), engine.here.turns.me().to_owned(), engine.config.clone())
    };
    let export = Export::new(parts, format, zip);
    let to = match (ask, export.zipped()) {
        (true, true) => dialog(&window).set_file_name(export.name()).add_filter("Zip", &["zip"]).save_file(),
        (true, false) => dialog(&window).set_title("Export all conversations to").pick_folder(),
        (false, _) => match downloads(window.app_handle()).and_then(|dir| export.place(&dir)) {
            Ok(to) => Some(to),
            Err(e) => return exported(&window, Err(e)),
        },
    };
    let Some(to) = to else { return };
    let done = export.write(&config, &folder, &to, &me);
    exported(&window, done.map(|_| to));
}

/// Pick files to import from, and say what they hold. None when nothing was picked.
#[tauri::command(async)]
pub fn import_pick(window: WebviewWindow) -> Option<Held> {
    let picked = dialog(&window).set_title("Import").add_filter("Exports", &["json", "zip"]).pick_files()?;
    let held = backup::peek(&picked);
    *locked(&window.state::<Call>().picked) = picked;
    Some(held)
}

/// Take the parts ticked from the files picked last, and say in a line what was added.
#[tauri::command(async)]
pub fn import_take(window: WebviewWindow, parts: Parts) -> Result<String, String> {
    let call = window.state::<Call>();
    let paths = std::mem::take(&mut *locked(&call.picked));
    if paths.is_empty() {
        return Err("no files picked".into());
    }
    let (config, folder) = {
        let engine = call.lock(&window);
        (engine.config.clone(), engine.folder())
    };
    // What was taken before a part failed is there all the same: look at it again either way.
    let taken = backup::take(&config, &folder, &paths, parts);
    let mut taken = said(taken.inspect_err(|_| call.with(&window, |engine| engine.restored(None))))?;
    let changed = taken.config.take();
    call.with(&window, |engine| engine.restored(changed));
    crate::hotkeys::follow(window.app_handle());
    Ok(taken.line())
}
