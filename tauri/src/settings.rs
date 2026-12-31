//! Commands of the settings window: the settings, voices, servers and connectors.

use crate::hotkeys::{self, Problems};
use crate::workspace::Unsaved;
use crate::{Call, locked, phone, said, zoom};
use roundtable::backend::{Login, Offered};
use roundtable::config::{self, Agent, Config, Seat};
use roundtable::door::models_of;
use roundtable::engine::Engine;
use roundtable::mcp::{self, Probed};
use roundtable::prompt::{self, Block, Told};
use roundtable::turns::Who;
use roundtable::{api, appearance, audio, check, plugin};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

/// How long a server has to answer when the settings window asks it something.
const ANSWER: Duration = Duration::from_secs(10);

/// What the settings window needs besides the settings themselves.
#[derive(Serialize)]
pub struct Settings {
    config: Config,
    /// The seats of the conversation on screen, which are its own.
    cast: Vec<Seat>,
    /// Those of them a line names: their names stay.
    fixed: Vec<String>,
    /// The voice files there are to choose from.
    voices: Vec<String>,
    /// Names to give a seat at random: for a female voice, then for a male one.
    names: [&'static [&'static str]; 2],
    /// A new seat of each agent, as it comes, and of each server in `providers.toml`.
    agents: Vec<Seat>,
    /// The servers in `providers.toml`, without their keys: a seat may pick one.
    servers: Vec<config::Server>,
    /// The connectors in `connectors.toml`, without their headers' values.
    connectors: Vec<config::Link>,
    max_seats_limit: usize,
    max_name: usize,
    /// What you are called while your name is left empty.
    account: String,
    build: &'static str,
    /// When the exe was built, in Unix seconds.
    built: &'static str,
    /// `CHANGELOG.md` as it was when the exe was built, for the About page.
    changelog: &'static str,
    /// `docs/dependencies.md`, likewise.
    dependencies: &'static str,
    max_reply_cap: u32,
    zoom: (u32, u32),
    /// The font families installed in Windows, to pick from.
    fonts: Vec<String>,
    /// The ranges of the Appearance page: message size, code size, line spacing, message width.
    look: [(u32, u32); 4],
    /// Every plugin built into the app, to turn on or off.
    plugins: Vec<plugin::Listed>,
    /// Each block the seats are told, in the app's words, and how long one's own may be.
    wordings: &'static [prompt::Text],
    max_wording: usize,
    /// Which of the hotkeys do not work, and why.
    hotkeys: Problems,
}

#[tauri::command]
pub fn settings(window: WebviewWindow, call: State<Call>) -> Settings {
    let engine = call.lock(&window);
    let config = engine.config.clone();
    let named = engine.here.cast.iter().filter(|seat| engine.here.turns.names(seat.who()));
    Settings {
        cast: engine.here.cast.clone(),
        fixed: named.map(|seat| seat.name.clone()).collect(),
        voices: config.voices(),
        names: [config::FEMALE_NAMES, config::MALE_NAMES],
        agents: engine.fresh_seats(),
        servers: engine.servers(),
        connectors: engine.links(),
        max_seats_limit: config::MAX_SEATS_LIMIT,
        max_name: config::MAX_NAME_CHARS,
        account: Config { name: String::new(), ..config.clone() }.me(),
        build: roundtable::BUILD,
        built: env!("BUILD_TIME"),
        changelog: include_str!("../../CHANGELOG.md"),
        dependencies: include_str!("../../docs/dependencies.md"),
        max_reply_cap: config::MAX_REPLY_CAP,
        zoom: (*config::ZOOM.start(), *config::ZOOM.end()),
        fonts: appearance::fonts(),
        look: [appearance::MESSAGE_SIZE, appearance::CODE_SIZE, appearance::LINE_SPACING, appearance::MESSAGE_WIDTH]
            .map(|range| (*range.start(), *range.end())),
        plugins: plugin::listed(),
        wordings: &prompt::TEXTS,
        max_wording: prompt::MAX_WORDING_CHARS,
        hotkeys: hotkeys::problems(window.app_handle()),
        config,
    }
}

/// What the app needs and whether it is there, for the list in an empty conversation. The lock
/// is not held while the devices and files are looked at.
#[tauri::command(async)]
pub fn setup(call: State<'_, Call>) -> Vec<check::Need> {
    let (config, found) = {
        let engine = locked(&call.engine);
        (engine.config.clone(), Agent::SEATED.map(|agent| (agent, engine.has_cli(agent))))
    };
    let mut needs = check::setup(&config, audio::has_mic(), |agent| found.contains(&(agent, true)));
    let claude = locked(&call.engine).cli(Agent::Claude);
    check::sign_in(&mut needs, Agent::Claude, || claude.is_ok_and(|cli| cli.login() == Some(Login::None)));
    needs
}

/// What an agent's CLI is signed in with, where it says: Claude's does. The lock is not held while it is asked.
#[tauri::command(async)]
pub fn cli_login(call: State<'_, Call>, agent: Agent) -> Option<Login> {
    let cli = locked(&call.engine).cli(agent).ok()?;
    cli.login()
}

/// The settings as shipped, for the Defaults button. Nothing is applied.
#[tauri::command]
pub fn default_settings() -> Config {
    Config::default()
}

/// What became of settings that were applied.
#[derive(Serialize)]
pub struct Applied {
    /// False if they could not be written to `roundtable.toml`.
    saved: bool,
    /// Files & editor was to be turned off, but stays on: a file has unsaved changes.
    kept: bool,
    /// Each seat's name as it is now: a name that was taken has been given a number.
    names: Vec<String>,
    /// Which of the hotkeys do not work, and why.
    hotkeys: Problems,
}

/// Put edited settings into effect and write them to `roundtable.toml`.
#[tauri::command]
pub fn apply_settings(
    window: WebviewWindow,
    app: AppHandle,
    call: State<Call>,
    unsaved: State<Unsaved>,
    mut config: Config,
) -> Result<Applied, String> {
    config.tidy();
    // The editor goes with its files: not while one, in any window, has changes to lose.
    let editing = locked(&unsaved.0).values().any(|files| *files > 0);
    let kept = editing && call.needs("workspace").is_ok() && !plugin::is_on(&config, "workspace");
    if kept {
        config.plugins.insert("workspace".into(), true);
    }
    zoom(&app, config.zoom);
    // The other windows look the same at once; this one's page has done it already.
    for (label, other) in app.webview_windows() {
        if label != window.label() {
            let _ = other.emit_to(&label, "look", &config.appearance);
        }
    }
    let mut other_versions = false;
    let mut applied = call.with(&window, |engine| {
        other_versions = engine.config.update_channel != config.update_channel;
        // The page never sees the folder the settings live in.
        config.base = engine.config.base.clone();
        let saved = engine.apply(config);
        let names = engine.config.seats.iter().map(|seat| seat.name.clone()).collect();
        Applied { saved, kept, names, hotkeys: Problems::new() }
    });
    phone::follow(&app);
    applied.hotkeys = hotkeys::follow(&app);
    if other_versions {
        crate::update::changed(&app);
    }
    Ok(applied)
}

/// What the agent at this place in the settings would be told with these settings, as asked
/// when you name nobody, in a call with every agent offered under Add a seat. No
/// conversation's instructions: it is in none.
#[tauri::command]
pub fn told(window: WebviewWindow, call: State<Call>, seat: usize, mut config: Config) -> Result<Vec<Block>, String> {
    config.tidy();
    let seat = config.seats.get(seat).ok_or("no such seat")?;
    let who = seat.who();
    let others: Vec<Who> = config.enabled().into_iter().filter(|w| *w != who).collect();
    let engine = call.lock(&window);
    // As in a new conversation, which uses them while the plugin is on.
    let recalled = roundtable::plugin::is_on(&config, roundtable::plugin::memories::ID).then(|| {
        let known = roundtable::memories::Known::of(&engine.config.base, &seat.id);
        prompt::Recalled { pinned: known.pinned(), search: engine.takes_tools(seat) }
    });
    Ok(prompt::blocks(
        who,
        &Told {
            human: &config.me(),
            others: &others,
            goes_on: config.until_tagged,
            language: &config.reply_language,
            about: &config.about,
            connectors: &engine.connectors_new(seat),
            general: &config.instructions,
            own: &seat.instructions,
            files: seat.files,
            images: plugin::is_on(&config, plugin::images::ID),
            reacts: seat.reacts,
            whispers: config.whispers,
            open_notes: config.open_notes,
            memories: recalled.as_ref(),
            web: (plugin::is_on(&config, plugin::web::ID) && engine.takes_tools(seat)).then(|| config.web.searches()),
            board: plugin::is_on(&config, plugin::board::ID),
            commands: plugin::is_on(&config, plugin::commands::ID),
            reminders: plugin::is_on(&config, plugin::reminders::ID),
            dice: plugin::is_on(&config, plugin::dice::ID) && engine.takes_tools(seat),
            wordings: Some(&config.prompt),
            ..Told::default()
        },
    ))
}

/// The id of an agent, to give it a memory of its own: made now if it had none.
#[tauri::command]
pub fn agent_id(window: WebviewWindow, call: State<Call>, name: String) -> Result<String, String> {
    call.with(&window, |engine| engine.agent_id(&name)).ok_or_else(|| format!("there is no agent {name}"))
}

/// The volumes are heard while a slider moves, before the change is saved.
#[tauri::command]
pub fn set_volumes(window: WebviewWindow, call: State<Call>, voices: u32, sounds: u32) {
    call.lock(&window).set_volumes(voices, sounds)
}

/// The volumes as set by the speaker button, saved. A window with its settings open takes them over.
#[tauri::command]
pub fn keep_volumes(window: WebviewWindow, call: State<Call>, voices: u32, sounds: u32) {
    call.with(&window, |engine| engine.keep_volumes(voices, sounds));
    let _ = window.app_handle().emit("settings-changed", ());
}

/// Play a sample of a voice as set up in the settings window.
#[tauri::command]
pub fn preview(window: WebviewWindow, call: State<Call>, key: String, voice: Seat) {
    call.with(&window, |engine| engine.preview(key, voice))
}

#[tauri::command]
pub fn hush(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::hush)
}

/// Write the servers to `providers.toml`. Their keys are sent only to be written, never back.
#[tauri::command]
pub fn save_servers(window: WebviewWindow, call: State<Call>, servers: Vec<config::Server>) -> Result<(), String> {
    call.with(&window, |engine| engine.save_servers(&servers))
}

/// The models offered by the server a seat (as drafted on the page) talks to. The lock is not
/// held while the server is asked.
#[tauri::command(async)]
pub fn list_models(call: State<'_, Call>, seat: Seat) -> Result<Vec<String>, String> {
    let provider = locked(&call.engine).server_of(&seat).ok_or("no server for this seat in providers.toml")?;
    models_of(provider)
}

/// The models an agent's CLI has and which is its default, asked `again` or as it said before.
/// The lock is not held while it is asked.
#[tauri::command(async)]
pub fn cli_models(call: State<'_, Call>, agent: Agent, again: bool) -> Result<Offered, String> {
    let cli = locked(&call.engine).cli(agent)?;
    said(cli.offered(again))
}

/// What the model of an Ollama seat (as drafted on the page) can do, where its server says so.
/// A seat of any other agent gets nothing and its server is not asked: only Ollama is known to
/// answer this without loading a model.
#[tauri::command(async)]
pub fn model_abilities(call: State<'_, Call>, seat: Seat) -> Result<Option<api::Abilities>, String> {
    if seat.agent != config::Agent::Ollama {
        return Ok(None);
    }
    let Some(provider) = locked(&call.engine).server_of(&seat) else { return Ok(None) };
    let provider = said(provider.expanded())?;
    let model = if seat.model.trim().is_empty() { provider.model.clone() } else { seat.model.clone() };
    said(api::abilities(&provider, &model, ANSWER))
}

/// The most tokens the model of a seat (as drafted on the page) takes, where its CLI or server
/// says: asked of the server when it is not known yet. Never what the user set it to.
#[tauri::command(async)]
pub fn model_capacity(call: State<'_, Call>, seat: Seat) -> Result<Option<u64>, String> {
    let (known, provider) = {
        let engine = locked(&call.engine);
        (engine.capacity(&seat), engine.server_of(&seat))
    };
    if known.is_some() || config::Agent::SEATED.contains(&seat.agent) {
        return Ok(known);
    }
    let Some(provider) = provider else { return Ok(None) };
    let provider = said(provider.expanded())?;
    let model = if seat.model.trim().is_empty() { provider.model.clone() } else { seat.model.clone() };
    said(api::capacity(&provider, &model, seat.agent == config::Agent::Ollama, ANSWER))
}

/// The models of a server as it is on its page, saved or not: also how its connection is tested.
#[tauri::command(async)]
pub fn server_models(call: State<'_, Call>, server: config::Server) -> Result<Vec<String>, String> {
    let provider = locked(&call.engine).server_draft(&server);
    models_of(provider)
}

/// Write the connectors to `connectors.toml`. Header values are sent only to be written, never
/// back.
#[tauri::command]
pub fn save_connectors(window: WebviewWindow, call: State<Call>, connectors: Vec<config::Link>) -> Result<(), String> {
    call.with(&window, |engine| engine.save_connectors(&connectors))
}

/// The tools of a connector as it is on its page, saved or not, asked for with the headers of
/// each of its tables: also how its connection is tested. The lock is not held meanwhile.
#[tauri::command(async)]
pub fn connector_tools(call: State<'_, Call>, connector: config::Link) -> Result<Probed, String> {
    let url = connector.url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("it needs an address starting with http:// or https://".into());
    }
    let drafts = locked(&call.engine).link_draft(&connector);
    Ok(mcp::probe(drafts, ANSWER))
}
