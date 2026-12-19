//! Commands about the app's scenarios.

use crate::{Call, dialog, locked, said};
use roundtable::config::{FEMALE_NAMES, MALE_NAMES};
use roundtable::scenario::{self, Gender, Scenario};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{Manager, State, WebviewWindow};

/// What the page is shown of a scenario before it starts: names, each with its file's first
/// paragraph for hover help and, for a character, its role as a woman and as a man.
#[derive(Serialize)]
pub struct Peek {
    title: String,
    summary: String,
    characters: Vec<(String, String, [String; 2])>,
    modifiers: Vec<(String, String)>,
    opening: bool,
    actions: bool,
    /// The agent each character is offered with, empty for any; none when no character has one.
    players: Vec<String>,
    /// Each character's gender as the scenario has it; none when no character has one.
    genders: Vec<Gender>,
    /// The app's names to pick one at random from: a woman's, then a man's.
    names: [&'static [&'static str]; 2],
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
    let shown = said(read.gendered(&read.genders))?;
    let all = |gender| said(read.gendered(&vec![gender; read.characters.len()]));
    let (women, men) = (all(Gender::Woman)?, all(Gender::Man)?);
    let role = |of: &Scenario, i: usize| scenario::role(&of.characters[i].1).to_string();
    let peek = Peek {
        title: read.title.clone(),
        summary: read.summary.clone(),
        characters: shown
            .characters
            .iter()
            .enumerate()
            .map(|(i, (name, text))| (name.clone(), scenario::gist(text), [role(&women, i), role(&men, i)]))
            .collect(),
        modifiers: shown.modifiers.iter().map(|(name, text)| (name.clone(), scenario::gist(text))).collect(),
        opening: !read.opening.is_empty(),
        actions: read.actions,
        players: read.players.clone(),
        genders: read.genders.clone(),
        names: [FEMALE_NAMES, MALE_NAMES],
    };
    *locked(&call.scenario) = Some(read);
    Ok(peek)
}

/// Start a conversation from the scenario picked last. `cast` is what each character, by its
/// place, is called and is, and the agent that plays it; the one at `plays`, if any, is the user's.
/// With `actions` the characters show what they do. Gives back its opening, for the message box.
#[tauri::command]
pub fn scenario_take(
    window: WebviewWindow,
    call: State<Call>,
    cast: Vec<(String, Gender, String)>,
    plays: Option<usize>,
    modifiers: Vec<usize>,
    actions: bool,
) -> Result<String, String> {
    let taken = locked(&call.scenario).take();
    let genders: Vec<Gender> = cast.iter().map(|(_, gender, _)| *gender).collect();
    let (names, agents): (Vec<String>, Vec<String>) = cast.into_iter().map(|(name, _, agent)| (name, agent)).unzip();
    let read = said(taken.ok_or("no scenario picked")?.gendered(&genders))?;
    let mut read = said(read.renamed(&names))?;
    read.actions = actions;
    call.with(&window, |engine| engine.scenario(&read, &agents, &modifiers, plays));
    Ok(read.opening)
}
