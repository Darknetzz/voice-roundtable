//! Commands about the app's scenarios.

use crate::{Call, dialog, locked, said};
use roundtable::config::{FEMALE_NAMES, MALE_NAMES};
use roundtable::engine::Key;
use roundtable::scenario::{self, Added, Gender, Origin, Part, Scenario, Texts};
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
    /// The real name of each character that has one beside its name here; none when no one has.
    real: Vec<String>,
    /// The groups its characters are in, each once, for one added here.
    groups: Vec<String>,
    /// The app's names to pick one at random from: a woman's, then a man's.
    names: [&'static [&'static str]; 2],
    /// Most seats a conversation holds.
    seats: usize,
}

/// A conversation started from a scenario, named as the page's `View` names it, and its opening.
#[derive(Serialize)]
pub struct Started {
    current: Option<u64>,
    key: Key,
    opening: String,
}

/// What the conversation's settings are told of the scenario it came from.
#[derive(Serialize, Default)]
pub struct Source {
    id: String,
    title: String,
    /// The conversation's texts as the scenario has them now; none when it cannot be read.
    texts: Option<Texts>,
    /// Why not.
    problem: String,
}

/// The folder of the app's own scenarios, beside the conversations.
fn library(call: &Call) -> Result<PathBuf, String> {
    call.needs("scenarios")?;
    Ok(locked(&call.engine).config.path("scenarios".as_ref()))
}

/// The app's scenarios, by title.
#[tauri::command(async)]
pub fn scenarios(call: State<Call>) -> Result<Vec<scenario::Entry>, String> {
    Ok(scenario::list(&library(&call)?))
}

/// One of the app's scenarios, whole, for its settings page.
#[tauri::command(async)]
pub fn scenario_get(call: State<Call>, id: String) -> Result<Scenario, String> {
    said(scenario::load(&library(&call)?, &id))
}

/// Save one of the app's scenarios as the settings page has it.
#[tauri::command(async)]
pub fn scenario_save(call: State<Call>, id: String, scenario: Scenario) -> Result<(), String> {
    said(scenario::save(&library(&call)?, &id, &scenario))
}

/// A new scenario with one character to fill in. Gives back its id.
#[tauri::command(async)]
pub fn scenario_new(call: State<Call>, title: String) -> Result<String, String> {
    said(scenario::create(&library(&call)?, &title))
}

/// A copy of a scenario. Gives back its id.
#[tauri::command(async)]
pub fn scenario_copy(call: State<Call>, id: String) -> Result<String, String> {
    said(scenario::copy(&library(&call)?, &id))
}

/// The page of a scenario was left: one with nothing filled in goes. Whether it did.
#[tauri::command(async)]
pub fn scenario_left(call: State<Call>, id: String) -> Result<bool, String> {
    Ok(scenario::drop_blank(&library(&call)?, &id))
}

/// Move a scenario to the recycle bin.
#[tauri::command(async)]
pub fn scenario_delete(call: State<Call>, id: String) -> Result<(), String> {
    said(scenario::delete(&library(&call)?, &id))
}

/// Pick a scenario's folder and copy it among the app's. Gives back its id, None when nothing
/// was picked.
#[tauri::command(async)]
pub fn scenario_import(window: WebviewWindow) -> Result<Option<String>, String> {
    let kept = library(&window.state::<Call>())?;
    let Some(folder) = dialog(&window).set_title("A scenario's folder").pick_folder() else { return Ok(None) };
    said(scenario::import(&kept, &folder).map(Some))
}

/// Read one of the app's scenarios to start, and say what it holds.
#[tauri::command(async)]
pub fn scenario_open(window: WebviewWindow, id: String) -> Result<Peek, String> {
    let call = window.state::<Call>();
    let read = said(scenario::load(&library(&call)?, &id))?;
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
        real: read.real.clone(),
        groups: roundtable::config::tags(&read.groups.concat()),
        names: [FEMALE_NAMES, MALE_NAMES],
        seats: locked(&call.engine).config.max_seats,
    };
    *locked(&call.scenario) = Some((id, read));
    Ok(peek)
}

/// Start a conversation from the scenario picked last. `cast` is what each character, by its
/// place, is called and is, the agent that plays it and its real name, if it has one; the one at `plays`, if any, is the user's.
/// Those at `gone` are left out, and `added` has the instructions, what everyone knows and the groups of
/// characters of this conversation alone, the last in `cast`: the scenario kept is not changed. With `actions` the
/// characters show what they do. Gives back the opening for the message box, and the conversation
/// it is for; none when it did not start.
#[tauri::command]
pub fn scenario_take(
    window: WebviewWindow,
    cast: Vec<(String, Gender, String, String)>,
    plays: Option<usize>,
    gone: Vec<usize>,
    added: Vec<Added>,
    modifiers: Vec<usize>,
    actions: bool,
) -> Result<Option<Started>, String> {
    let call = window.state::<Call>();
    call.needs("scenarios")?;
    let (id, read) = said(locked(&call.scenario).take().ok_or("no scenario picked"))?;
    let own = read.characters.len();
    if cast.len() != own + added.len() {
        return Err("the characters are not the scenario's".into());
    }
    let genders: Vec<Gender> = cast.iter().map(|(_, gender, ..)| *gender).collect();
    let real: Vec<String> = cast.iter().map(|(.., real)| real.clone()).collect();
    let (names, agents): (Vec<String>, Vec<String>) = cast.into_iter().map(|(name, _, agent, _)| (name, agent)).unzip();
    let called = names[own..].iter().cloned().zip(genders[own..].iter().copied());
    let added: Vec<_> =
        added.into_iter().zip(called).map(|(one, (name, gender))| Added { name, gender, ..one }).collect();
    // What the texts are taken from the files again by, later.
    let files: Vec<String> = read.characters.iter().map(|(name, _)| name.clone()).collect();
    let ticked = modifiers.iter().filter_map(|i| read.modifiers.get(*i)).map(|(name, _)| name.clone()).collect();
    let read = said(read.gendered(&genders[..own]))?;
    let mut read = said(read.renamed(&names[..own], &real[..own]).and_then(|read| read.with(&added)))?;
    read.actions = actions;
    let part = |(i, file): (usize, &String)| Part {
        file: file.clone(),
        name: read.characters[i].0.clone(),
        gender: genders[i],
        real: read.real.get(i).cloned().unwrap_or_default(),
        gone: gone.contains(&i),
    };
    let later = read.characters[own..].iter().zip(&added);
    let origin = Origin {
        id,
        title: read.title.clone(),
        parts: files.iter().enumerate().map(part).collect(),
        plays,
        added: later.map(|((name, _), one)| Added { name: name.clone(), text: String::new(), ..one.clone() }).collect(),
        modifiers: ticked,
    };
    let (current, key, started) = call.with(&window, |engine| {
        let was = engine.here.key;
        engine.scenario(&read, &agents, &modifiers, plays, &gone);
        let started = engine.here.key != was;
        if started {
            engine.came_from(Some(origin));
        }
        (engine.here.current, engine.here.key, started)
    });
    Ok(started.then_some(Started { current, key, opening: read.opening }))
}

/// The scenario the conversation on screen came from, with its texts as the files are now. None if it came from none.
#[tauri::command]
pub fn scenario_source(window: WebviewWindow, call: State<Call>) -> Result<Option<Source>, String> {
    let kept = library(&call)?;
    let Some(origin) = call.lock(&window).here.origin.clone() else { return Ok(None) };
    let source = Source { id: origin.id, title: origin.title, ..Source::default() };
    let read = match scenario::load(&kept, &source.id) {
        Ok(read) => read,
        Err(e) => return Ok(Some(Source { problem: format!("{e:#}"), ..source })),
    };
    let title = read.title.clone();
    Ok(Some(match call.lock(&window).scenario_texts(&read) {
        Ok(texts) => Source { title, texts: Some(texts), ..source },
        Err(e) => Source { title, problem: format!("{e:#}"), ..source },
    }))
}

/// Tie the conversation on screen to one of the app's scenarios, or (none) to no scenario. False if none of
/// its seats is a character of that.
#[tauri::command]
pub fn scenario_tie(window: WebviewWindow, call: State<Call>, id: Option<String>) -> Result<bool, String> {
    let kept = library(&call)?;
    let Some(id) = id else {
        call.with(&window, |engine| engine.came_from(None));
        return Ok(true);
    };
    let read = said(scenario::load(&kept, &id))?;
    Ok(call.with(&window, |engine| engine.tie_scenario(&id, &read)))
}
