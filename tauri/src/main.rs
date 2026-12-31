//! Voice Roundtable in a webview (Tauri).
//!
//! The page in `ui/` draws; this file owns the `Engine`, ticks it, makes the windows and tells
//! their pages what changed. What a page is sent is built in `roundtable::view`; the commands it calls are
//! in the other modules, by area.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod clipboard;
mod conversation;
#[cfg(target_os = "linux")]
mod desktop;
mod export;
mod hotkeys;
mod notify;
mod phone;
#[cfg(target_os = "linux")]
mod portal;
mod scenarios;
mod settings;
mod update;
mod workspace;

use crate::workspace::{Owners, Unsaved};
use roundtable::appearance::Appearance;
use roundtable::config::Config;
use roundtable::door::{self, Changed, Door, FRAME, Meter, Phones, Windows, is_phone, locked, said};
use roundtable::engine::{Activity, Engine, Key};
use roundtable::plugin;
use roundtable::remote::Remote;
use roundtable::scenario::Scenario;
use roundtable::terminal::Terminals;
use roundtable::view::{View, view};
use roundtable::workspace::{Watch, watch};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

/// The engine, and the way to make the pump look at it again.
struct Call {
    engine: Arc<Mutex<Engine>>,
    windows: Windows,
    wake: Sender<()>,
    /// The page has just loaded: send it everything again.
    fresh: Arc<AtomicBool>,
    /// Files picked to import from, kept here until the page says which parts to take: the
    /// page never names a file for the app to read.
    picked: Mutex<Vec<PathBuf>>,
    /// The scenario picked last, by id, as it was read, until the page says who plays whom.
    scenario: Mutex<Option<(String, Scenario)>>,
}

impl Call {
    /// The engine, working on the conversation this window shows.
    fn lock(&self, window: &WebviewWindow) -> MutexGuard<'_, Engine> {
        let mut engine = locked(&self.engine);
        let mut windows = locked(&self.windows);
        let key = windows.get(window.label()).copied().unwrap_or_default();
        windows.insert(window.label().to_string(), engine.show(key));
        engine
    }

    /// An error for the page while a plugin is off: its commands do nothing then.
    fn needs(&self, id: &str) -> Result<(), String> {
        if plugin::is_on(&locked(&self.engine).config, id) {
            return Ok(());
        }
        let name = plugin::by_id(id).map_or(id, |plugin| plugin.name());
        Err(format!("{name} is off: turn it on under Settings, Plugins"))
    }

    /// Do something to the conversation this window shows and have the page hear about it. The
    /// window shows the conversation the engine is working on after: another, if it opened one.
    fn with<T>(&self, window: &WebviewWindow, change: impl FnOnce(&mut Engine) -> T) -> T {
        let mut engine = self.lock(window);
        let out = change(&mut engine);
        locked(&self.windows).insert(window.label().to_string(), engine.here.key);
        drop(engine);
        let _ = self.wake.send(());
        out
    }
}

/// Text and controls at the size in the settings.
fn zoom(app: &AppHandle, percent: u32) {
    for window in app.webview_windows().values() {
        let _ = window.set_zoom(percent as f64 / 100.0);
    }
}

/// What a window was last sent, and the watch on its projects' folders.
#[derive(Default)]
struct Sent {
    view: Option<View>,
    bars: Option<Activity>,
    watched: Vec<PathBuf>,
    watch: Option<Watch>,
}

/// The conversations shown in windows other than this one. A phone shows one beside a window.
fn elsewhere(windows: &HashMap<String, Key>, label: &str) -> Vec<Key> {
    windows.iter().filter(|(other, _)| *other != label && !is_phone(other)).map(|(_, key)| *key).collect()
}

/// Say in a window's conversation which of its projects' folders are not watched, so a file
/// tree that stops following the disk is no surprise.
fn unwatched(engine: &Mutex<Engine>, windows: &Windows, label: &str, watch: &anyhow::Result<Watch>) {
    let notes: Vec<String> = match watch {
        Ok(watch) => watch
            .missed
            .iter()
            .map(|(folder, why)| format!("Changes in {} are not followed: {why}", folder.display()))
            .collect(),
        Err(e) => vec![format!("Changes to the projects' files are not followed: {e:#}")],
    };
    if notes.is_empty() {
        return;
    }
    let mut engine = locked(engine);
    let Some(key) = locked(windows).get(label).copied() else { return };
    engine.show(key);
    notes.iter().for_each(|note| engine.here.turns.note(note));
}

/// Ticks the engine whenever something happened, and while the bars move, and sends the page
/// what changed: `state` for the view, `level` for the activity bars (the loudness at the mic
/// or the speaker). A phone gets the same, less what it does not draw (`door.rs`).
fn pump(
    app: AppHandle,
    engine: Arc<Mutex<Engine>>,
    windows: Windows,
    woken: Receiver<()>,
    fresh: Arc<AtomicBool>,
    phones: Arc<Phones>,
) {
    let mut sent: HashMap<String, Sent> = HashMap::new();
    let (mut told, mut meter) = (door::Sent::default(), Meter::default());
    let mut wait = FRAME;
    loop {
        if woken.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        while woken.try_recv().is_ok() {}
        if fresh.swap(false, Ordering::Relaxed) {
            sent.values_mut().for_each(|s| (s.view, s.bars) = (None, None));
        }
        let (frames, calls, quiet, news, mut moving) = {
            let mut engine = locked(&engine);
            let mut windows = locked(&windows);
            let shown: Vec<Key> = windows.values().copied().collect();
            let quiet = engine.tick(&shown);
            let news = (std::mem::take(&mut engine.news), engine.config.notifications);
            let meter = meter.now(&engine);
            let calls = door::frames(&mut engine, &mut windows, &phones, meter);
            let labels: Vec<String> = windows.keys().filter(|label| !is_phone(label)).cloned().collect();
            let mut frames = Vec::new();
            for label in labels {
                let key = engine.show(windows[&label]);
                windows.insert(label.clone(), key);
                let activity = engine.activity(meter);
                let view = view(&engine, &elsewhere(&windows, &label));
                // Nothing shows their files while that is off.
                let files = plugin::is_on(&engine.config, "workspace");
                let projects = if files { engine.here.projects.clone() } else { Vec::new() };
                frames.push((label, view, activity, projects));
            }
            (frames, calls, quiet, news, engine.mic_open())
        };
        let (news, here) = news;
        if !news.is_empty() && !notify::in_front(&app) {
            app.state::<Remote>().tell(news.clone());
            if here {
                notify::tell(&app, news);
            }
        }
        moving |= told.send(calls);
        sent.retain(|label, _| frames.iter().any(|(shown, ..)| shown == label));
        for (label, view, activity, projects) in frames {
            moving |= activity.moving;
            let was = sent.entry(label.clone()).or_default();
            let folders: Vec<PathBuf> = projects.iter().map(|p| p.path.clone()).collect();
            if folders != was.watched {
                let (page, to) = (app.clone(), label.clone());
                // The page hears which folders changed, each by its project's place and a path in it.
                let watch = watch(&projects, move |changes| drop(page.emit_to(&to, "files", changes)));
                unwatched(&engine, &windows, &label, &watch);
                (was.watched, was.watch) = (folders, watch.ok());
            }
            if was.view.as_ref() != Some(&view) {
                let _ = app.emit_to(&label, "state", &view);
                was.view = Some(view);
            }
            if was.bars != Some(activity) {
                let _ = app.emit_to(&label, "level", activity);
                was.bars = Some(activity);
            }
        }
        wait = if moving { FRAME } else { quiet.unwrap_or(Duration::from_secs(1)) };
    }
}

/// Bring forward the window that shows conversation `id`, if one does. False if none does.
fn raise(app: &AppHandle, call: &Call, id: u64) -> bool {
    let engine = locked(&call.engine);
    let windows = locked(&call.windows);
    let shows = |key: &Key| engine.conversation(*key).is_some_and(|c| c.current == Some(id));
    let Some(label) =
        windows.iter().find(|(label, key)| !is_phone(label) && shows(key)).map(|(label, _)| label.clone())
    else {
        return false;
    };
    if let Some(other) = app.get_webview_window(&label) {
        let _ = other.unminimize();
        let _ = other.set_focus();
    }
    true
}

/// Show conversation `id` in a window of its own, or with none a new conversation. The one in the
/// window that asks moves to the new window; one shown in another brings that forward. Async: a
/// window made on the main thread would wait on it forever (Windows).
#[tauri::command(async)]
fn open_window(window: WebviewWindow, app: AppHandle, id: Option<u64>) -> Result<(), String> {
    show(&app, id, Some(window.label()))
}

/// `open_window`, asked for by the window `from`, or by none: a notification that was clicked.
/// Not on the main thread.
fn show(app: &AppHandle, id: Option<u64>, from: Option<&str>) -> Result<(), String> {
    let call = app.state::<Call>();
    let own = |engine: &Engine, windows: &HashMap<String, Key>| {
        let key = *windows.get(from?)?;
        (id.is_some() && engine.conversation(key)?.current == id).then_some(key)
    };
    let moving = own(&locked(&call.engine), &locked(&call.windows)).is_some();
    if !moving && id.is_some_and(|id| raise(app, &call, id)) {
        return Ok(());
    }
    let (label, key, left, appearance, size) = {
        let mut engine = locked(&call.engine);
        let mut windows = locked(&call.windows);
        let key = engine.open_aside(id);
        // The window it leaves shows an empty one: a conversation is in one window at most.
        let left = own(&engine, &windows).and(from);
        if let Some(from) = left {
            windows.insert(from.to_string(), engine.blank_aside());
        }
        // Shown before the engine is let go, or the next tick would close it as idle.
        let label = free_label(&windows, key);
        windows.insert(label.clone(), key);
        (label, key, left, engine.config.appearance.clone(), engine.config.zoom)
    };
    let made = said(make_window(app, &label, &appearance));
    if made.is_err() {
        let mut windows = locked(&call.windows);
        windows.remove(&label);
        // Back where it was, unless that window was closed meanwhile.
        if let Some(shown) = left.and_then(|from| windows.get_mut(from)) {
            *shown = key;
        }
    }
    zoom(app, size);
    let _ = call.wake.send(());
    made
}

/// A label for a new window that shows conversation `key`. The window named after it may still be
/// there, showing another by now.
fn free_label(windows: &HashMap<String, Key>, key: Key) -> String {
    let first = format!("conv-{key}");
    let more = (2..).map(|n| format!("conv-{key}-{n}"));
    std::iter::once(first).chain(more).find(|label| !windows.contains_key(label)).unwrap_or_default()
}

/// A window from the one in `tauri.conf.json`, drawn in the theme from the start, not dark
/// first: the page reads it as it loads, and what system it is on.
fn make_window(app: &AppHandle, label: &str, appearance: &Appearance) -> anyhow::Result<()> {
    let mut made =
        app.config().app.windows.first().ok_or_else(|| anyhow::anyhow!("no window in tauri.conf.json"))?.clone();
    made.label = label.to_string();
    let look = format!(
        "window.appearanceAtStart = {}; window.platform = {:?};",
        serde_json::to_string(appearance)?,
        std::env::consts::OS
    );
    tauri::WebviewWindowBuilder::from_config(app, &made)?.initialization_script(&look).build()?;
    Ok(())
}

/// A file dialog over the window that asked for it.
fn dialog(window: &WebviewWindow) -> rfd::FileDialog {
    rfd::FileDialog::new().set_parent(window)
}

#[tauri::command]
fn state(window: WebviewWindow, call: State<Call>) -> View {
    call.fresh.store(true, Ordering::Relaxed);
    let engine = call.lock(&window);
    view(&engine, &elsewhere(&locked(&call.windows), window.label()))
}

/// Close the window that asks: its page calls this once it has asked about unsaved files. The
/// app ends with the last window.
#[tauri::command]
fn quit(window: WebviewWindow) {
    let _ = window.destroy();
}

fn main() -> anyhow::Result<()> {
    // Started by a seat's CLI to serve the project tools: no window then.
    if roundtable::project::serve_if_asked() || roundtable::web::read_if_asked() {
        return Ok(());
    }
    roundtable::login::adopt_path();
    #[cfg(target_os = "linux")]
    desktop::name();
    let config = Config::load()?;
    let size = config.zoom;
    let appearance = config.appearance.clone();
    let (wake, woken) = mpsc::channel();
    let notify = wake.clone();
    let engine = Arc::new(Mutex::new(Engine::new(
        config,
        Arc::new(move || {
            let _ = notify.send(());
        }),
    )));
    let fresh = Arc::new(AtomicBool::new(false));
    // The first window shows the conversation the engine starts with.
    let windows: Windows = Arc::new(Mutex::new(HashMap::from([("main".to_string(), locked(&engine).here.key)])));
    let (pumped, again, shown) = (engine.clone(), fresh.clone(), windows.clone());
    let phones = Arc::new(Phones::new(locked(&engine).site()));
    let ringing = phones.clone();
    let door = (engine.clone(), windows.clone(), wake.clone(), phones.clone());
    let (base, may_ring) = {
        let engine = locked(&engine);
        (engine.config.base.clone(), plugin::is_on(&engine.config, "phone"))
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Call { engine, windows, wake, fresh, picked: Mutex::default(), scenario: Mutex::default() })
        .manage(Unsaved::default())
        .manage(Terminals::default())
        .manage(Owners::default())
        .manage(update::Updates::default())
        .manage(hotkeys::Hotkeys::default())
        .on_window_event(|window, event| match event {
            // Files with unsaved changes: the page asks what to do with them, then closes.
            tauri::WindowEvent::CloseRequested { api, .. }
                if locked(&window.state::<Unsaved>().0).get(window.label()).is_some_and(|n| *n > 0) =>
            {
                api.prevent_close();
                let _ = window.emit_to(window.label(), "closing", ());
            }
            // Its conversation carries on until idle; what runs in its terminals ends.
            tauri::WindowEvent::Destroyed => {
                let label = window.label();
                locked(&window.state::<Call>().windows).remove(label);
                locked(&window.state::<Unsaved>().0).remove(label);
                let terminals = window.state::<Terminals>();
                locked(&window.state::<Owners>().0).retain(|(id, owner)| {
                    if owner == label {
                        terminals.close(*id);
                    }
                    owner != label
                });
                let _ = window.state::<Call>().wake.send(());
            }
            _ => {}
        })
        .setup(move |app| {
            make_window(app.handle(), "main", &appearance)?;
            let app = app.handle().clone();
            zoom(&app, size);
            let (engine, windows, wake, phones) = door;
            let pages = app.clone();
            // Every window's settings may be open; what they show of the phones they ask for (`phones`).
            let told = Box::new(move |changed| match changed {
                Changed::Settings => drop(pages.emit("settings-changed", ())),
                Changed::Phones => drop(pages.emit("phones", ())),
                // `pump` tells of it.
                Changed::News(_) => {}
            });
            app.manage(phones.clone());
            app.manage(Remote::new(&base, Arc::new(Door { engine, windows, wake, phones, told })));
            if may_ring {
                phone::follow(&app);
            }
            update::follow(&app);
            #[cfg(target_os = "linux")]
            if let Err(e) = desktop::introduce(&app) {
                eprintln!("the desktop was not told of the app: {e:#}");
            }
            hotkeys::follow(&app);
            std::thread::spawn(move || pump(app, pumped, shown, woken, again, ringing));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            state,
            conversation::start_call,
            conversation::end_call,
            conversation::set_mic,
            conversation::set_sound,
            conversation::cut,
            conversation::say,
            conversation::tell,
            conversation::attach_pick,
            conversation::attach_bytes,
            conversation::clipboard_image,
            conversation::conversation_sizes,
            conversation::attach_conversation,
            conversation::unattach,
            conversation::open_file,
            conversation::picture,
            conversation::send_now,
            conversation::retry,
            conversation::unqueue,
            conversation::take_back,
            conversation::edit_message,
            conversation::delete_message,
            conversation::react,
            conversation::open_link,
            settings::settings,
            settings::default_settings,
            settings::setup,
            settings::save_servers,
            settings::list_models,
            settings::cli_models,
            settings::cli_login,
            settings::server_models,
            settings::model_abilities,
            settings::model_capacity,
            settings::save_connectors,
            conversation::set_connectors,
            conversation::add_project,
            conversation::remove_project,
            conversation::run_task,
            conversation::always_run,
            conversation::set_auto_run,
            conversation::set_project_auto,
            conversation::run_command,
            conversation::always_command,
            conversation::set_commands_auto,
            conversation::forget_command,
            conversation::drop_task,
            conversation::hand_task,
            conversation::set_coder,
            conversation::tune_coder,
            conversation::project_sessions,
            conversation::tie_session,
            workspace::ws_list,
            workspace::ws_read,
            workspace::ws_stamp,
            workspace::ws_write,
            workspace::ws_create,
            workspace::ws_rename,
            workspace::ws_delete,
            workspace::ws_unsaved,
            workspace::plugin,
            quit,
            workspace::term_open,
            workspace::term_write,
            workspace::term_resize,
            workspace::term_close,
            settings::connector_tools,
            settings::apply_settings,
            settings::set_volumes,
            settings::keep_volumes,
            update::update_status,
            update::update_check,
            update::update_install,
            update::update_restart,
            phone::phones,
            phone::phone_pair,
            phone::phone_allow,
            phone::phone_keys_asked,
            phone::phone_keys,
            phone::phone_tasks,
            phone::phone_settings,
            phone::phone_forget,
            settings::preview,
            settings::hush,
            settings::told,
            conversation::told_here,
            conversation::notes_here,
            conversation::new_conversation,
            conversation::new_like,
            conversation::open_conversation,
            conversation::search_conversations,
            open_window,
            conversation::delete_conversation,
            conversation::archive_conversation,
            conversation::withhold_conversation,
            conversation::mute_conversation,
            conversation::pin_conversation,
            conversation::file_conversation,
            conversation::rename_folder,
            conversation::tag_conversation,
            conversation::rename_conversation,
            export::export_conversation,
            export::export_text,
            export::export_all,
            export::import_pick,
            export::import_take,
            scenarios::scenarios,
            scenarios::scenario_get,
            scenarios::scenario_save,
            scenarios::scenario_new,
            scenarios::scenario_left,
            scenarios::scenario_copy,
            scenarios::scenario_delete,
            scenarios::scenario_import,
            scenarios::scenario_open,
            scenarios::scenario_take,
            scenarios::scenario_source,
            scenarios::scenario_tie,
            conversation::add_seat,
            conversation::edit_seats,
            conversation::order_seats,
            conversation::join_conversation,
            conversation::leave_conversation,
            conversation::set_brief,
            conversation::set_character,
            conversation::set_past,
            conversation::set_memories,
            conversation::set_web,
            conversation::set_board,
            conversation::edit_board,
            conversation::undo_board,
            conversation::drop_reminder,
            conversation::board_change,
            conversation::answer_site,
            conversation::set_summary,
            conversation::edit_summary,
            conversation::write_summary,
            conversation::keep_memory,
            conversation::drop_memory,
            conversation::remember,
            settings::agent_id,
            conversation::set_actions,
            conversation::set_flow,
            conversation::set_whispers,
            conversation::set_open_notes,
            conversation::set_fair,
            conversation::set_tag_space,
            conversation::set_wording,
            conversation::sent_here,
            conversation::snippets
        ])
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // What runs in a terminal ends with the app.
                app.state::<Terminals>().close_all();
                // Ollama would hold the models for minutes after the window is gone.
                roundtable::api::unload();
                // Started again after an update, the app opens the same port.
                app.state::<Remote>().serve(None);
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_window_never_takes_the_label_of_one_that_is_there() {
        let mut windows = HashMap::from([("main".to_string(), 1)]);
        for label in ["conv-5", "conv-5-2", "conv-5-3"] {
            assert_eq!(free_label(&windows, 5), label);
            // It has moved on to another conversation since.
            windows.insert(label.to_string(), 9);
        }
    }
}
