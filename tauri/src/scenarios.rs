//! Commands about the app's scenarios.

use crate::{Call, dialog, locked, said};
use roundtable::config::{FEMALE_NAMES, MALE_NAMES};
use roundtable::scenario::{self, Scenario};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{Manager, State, WebviewWindow};

/// What the page is shown of a scenario before it starts: names, each with its file's first
/// paragraph for hover help and, for a character, its role.
#[derive(Serialize)]
pub struct Peek {
    title: String,
    summary: String,
    characters: Vec<(String, String, String)>,
    modifiers: Vec<(String, String)>,
    opening: bool,
    actions: bool,
    /// The agent each character is offered with, empty for any; none when no character has one.
    players: Vec<String>,
    /// The app's names to pick one at random from.
    names: Vec<&'static str>,
}

/// The folder of the app's own scenarios, beside the conversations.
fn library(call: &Call) -> PathBuf {
    locked(&call.engine).config.path("scenarios".as_ref())
}

/// The app's scenarios, by title.
#[tauri::command(async)]
pub fn scenarios(call: State<Call>) -> Vec<scenario::Entry> {
    scenario::list(&library(&call))
}

/// One of the app's scenarios, whole, for its settings page.
#[tauri::command(async)]
pub fn scenario_get(call: State<Call>, id: String) -> Result<Scenario, String> {
    said(scenario::load(&library(&call), &id))
}

/// Save one of the app's scenarios as the settings page has it.
#[tauri::command(async)]
pub fn scenario_save(call: State<Call>, id: String, scenario: Scenario) -> Result<(), String> {
    said(scenario::save(&library(&call), &id, &scenario))
}

/// A new scenario with one character to fill in. Gives back its id.
#[tauri::command(async)]
pub fn scenario_new(call: State<Call>, title: String) -> Result<String, String> {
    said(scenario::create(&library(&call), &title))
}

/// A copy of a scenario. Gives back its id.
#[tauri::command(async)]
pub fn scenario_copy(call: State<Call>, id: String) -> Result<String, String> {
    said(scenario::copy(&library(&call), &id))
}

/// Move a scenario to the recycle bin.
#[tauri::command(async)]
pub fn scenario_delete(call: State<Call>, id: String) -> Result<(), String> {
    said(scenario::delete(&library(&call), &id))
}

/// Pick a scenario's folder and copy it among the app's. Gives back its id, None when nothing
/// was picked.
#[tauri::command(async)]
pub fn scenario_import(window: WebviewWindow) -> Result<Option<String>, String> {
    let Some(folder) = dialog(&window).set_title("A scenario's folder").pick_folder() else { return Ok(None) };
    said(scenario::import(&library(&window.state::<Call>()), &folder).map(Some))
}

/// Read one of the app's scenarios to start, and say what it holds.
#[tauri::command(async)]
pub fn scenario_open(window: WebviewWindow, id: String) -> Result<Peek, String> {
    let call = window.state::<Call>();
    let read = said(scenario::load(&library(&call), &id))?;
    let peek = Peek {
        title: read.title.clone(),
        summary: read.summary.clone(),
        characters: read
            .characters
            .iter()
            .map(|(name, text)| (name.clone(), scenario::gist(text), scenario::role(text).to_string()))
            .collect(),
        modifiers: read.modifiers.iter().map(|(name, text)| (name.clone(), scenario::gist(text))).collect(),
        opening: !read.opening.is_empty(),
        actions: read.actions,
        players: read.players.clone(),
        names: FEMALE_NAMES.iter().chain(MALE_NAMES).copied().collect(),
    };
    *locked(&call.scenario) = Some(read);
    Ok(peek)
}

/// Start a conversation from the scenario picked last, each character played by the agent at
/// its place in `agents` under its name in `names`, but the one at `plays`, if any, by the user.
/// With `actions` the characters show what they do. Gives back its opening, for the message box.
#[tauri::command]
pub fn scenario_take(
    window: WebviewWindow,
    call: State<Call>,
    names: Vec<String>,
    agents: Vec<String>,
    plays: Option<usize>,
    modifiers: Vec<usize>,
    actions: bool,
) -> Result<String, String> {
    let taken = locked(&call.scenario).take();
    let mut read = said(taken.ok_or("no scenario picked")?.renamed(&names))?;
    read.actions = actions;
    call.with(&window, |engine| engine.scenario(&read, &agents, &modifiers, plays));
    Ok(read.opening)
}
