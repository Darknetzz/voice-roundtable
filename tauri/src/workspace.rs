//! Commands about the projects' files, the terminals and the plugins.

use crate::{Call, locked, said};
use roundtable::project::Project;
use roundtable::terminal::{Terminals, Told};
use roundtable::workspace::{self, Actor};
use roundtable::{backend, plugin};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{Emitter, Manager, State, WebviewWindow};

/// The projects of the conversation on screen, to work on without holding the engine. An error
/// while Files & editor is off.
fn projects_of(call: &Call, window: &WebviewWindow) -> Result<Vec<Project>, String> {
    call.needs("workspace")?;
    Ok(call.lock(window).here.projects.clone())
}

/// What is in a folder of a project: the project by its place in the list, the folder by its
/// path inside it. The page never names a path of the disk, here or in the commands below.
#[tauri::command(async)]
pub fn ws_list(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
) -> Result<Vec<workspace::Entry>, String> {
    said(workspace::list(&projects_of(&call, &window)?, Actor::User, project, &path))
}

/// A file's text, for the editor.
#[tauri::command(async)]
pub fn ws_read(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
) -> Result<workspace::Opened, String> {
    said(workspace::read(&projects_of(&call, &window)?, Actor::User, project, &path))
}

/// What a file is like on disk now, to tell whether one that is open changed.
#[tauri::command(async)]
pub fn ws_stamp(window: WebviewWindow, call: State<'_, Call>, project: usize, path: String) -> Result<String, String> {
    said(workspace::stamp_of(&projects_of(&call, &window)?, Actor::User, project, &path))
}

/// Save a file: only if it is as it was when read (`since`), unless `force`.
#[tauri::command(async)]
pub fn ws_write(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
    text: String,
    since: Option<String>,
    force: bool,
) -> Result<workspace::Saved, String> {
    said(workspace::write(&projects_of(&call, &window)?, Actor::User, project, &path, &text, since.as_deref(), force))
}

/// Make an empty file, or a folder.
#[tauri::command(async)]
pub fn ws_create(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
    dir: bool,
) -> Result<(), String> {
    said(workspace::create(&projects_of(&call, &window)?, Actor::User, project, &path, dir))
}

#[tauri::command(async)]
pub fn ws_rename(
    window: WebviewWindow,
    call: State<'_, Call>,
    project: usize,
    path: String,
    to: String,
) -> Result<(), String> {
    said(workspace::rename(&projects_of(&call, &window)?, Actor::User, project, &path, &to))
}

/// Move a file or folder to the recycle bin.
#[tauri::command(async)]
pub fn ws_delete(window: WebviewWindow, call: State<'_, Call>, project: usize, path: String) -> Result<(), String> {
    said(workspace::delete(&projects_of(&call, &window)?, Actor::User, project, &path))
}

/// How many files open in the editor hold changes that are not saved. While there are any,
/// closing the window asks the page first.
#[derive(Default)]
pub struct Unsaved(pub Mutex<HashMap<String, usize>>);

#[tauri::command]
pub fn ws_unsaved(window: WebviewWindow, unsaved: State<Unsaved>, count: usize) {
    locked(&unsaved.0).insert(window.label().to_string(), count);
}

/// The terminals open, each with the label of the window it is in.
#[derive(Default)]
pub struct Owners(pub Mutex<Vec<(u32, String)>>);

/// Open a terminal in a folder of a project, the size the page has room for, and say its
/// number. What it prints reaches the page as `term` events, base64, and its end as `term-exit`.
/// It starts nowhere but inside a project: the folder goes through the workspace's check.
#[tauri::command(async)]
pub fn term_open(
    window: WebviewWindow,
    call: State<'_, Call>,
    terminals: State<'_, Terminals>,
    project: usize,
    path: String,
    cols: u16,
    rows: u16,
) -> Result<u32, String> {
    call.needs("terminal")?;
    let (projects, settings) = {
        let engine = call.lock(&window);
        (engine.here.projects.clone(), engine.config.terminal.clone())
    };
    let folder = said(workspace::folder(&projects, Actor::User, project, &path))?;
    // What it prints goes to the window that opened it alone, and it ends with that window.
    let (app, label) = (window.app_handle().clone(), window.label().to_string());
    let to = label.clone();
    let id = said(terminals.open(&settings, &folder, cols, rows, move |id, told| {
        let _ = match told {
            Told::Printed(bytes) => app.emit_to(&to, "term", (id, backend::base64(&bytes))),
            Told::Ended => app.emit_to(&to, "term-exit", id),
        };
    }))?;
    locked(&window.state::<Owners>().0).push((id, label));
    Ok(id)
}

/// What was typed in a terminal.
#[tauri::command]
pub fn term_write(terminals: State<Terminals>, id: u32, data: String) -> Result<(), String> {
    said(terminals.write(id, data.as_bytes()))
}

#[tauri::command]
pub fn term_resize(terminals: State<Terminals>, id: u32, cols: u16, rows: u16) {
    terminals.resize(id, cols, rows)
}

/// Close a terminal and stop what runs in it.
#[tauri::command]
pub fn term_close(terminals: State<Terminals>, id: u32) {
    terminals.close(id)
}

/// Have a plugin that is on do something for the user (`Plugin::command`), with the projects of
/// the conversation on screen. The lock is not held meanwhile: git may take a while to push.
#[tauri::command(async)]
pub fn plugin(
    window: WebviewWindow,
    call: State<'_, Call>,
    id: String,
    name: String,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let (projects, on, config) = {
        let engine = call.lock(&window);
        (engine.here.projects.clone(), plugin::on(&engine.config), engine.config.clone())
    };
    let plugin = plugin::by_id(&id).filter(|_| on.contains(&id)).ok_or_else(|| format!("the {id} plugin is off"))?;
    said(plugin.command(&config, &projects, &name, args))
}
