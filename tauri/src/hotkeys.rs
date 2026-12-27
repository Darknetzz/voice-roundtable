//! Keys that work while another program has the focus (`[hotkeys]`). The page has no part in them but to
//! show which are set: they are registered here alone, by the plugin's Rust side, and under Wayland by the desktop (`portal`).

use crate::{Call, locked};
use roundtable::config::Config;
use roundtable::engine::Engine;
use roundtable::plugin;
use std::collections::BTreeMap;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

/// Why a key does not work, by what it is for.
pub type Problems = BTreeMap<&'static str, String>;

/// The keys registered last, and what was wrong with them.
#[derive(Default)]
pub struct Hotkeys(Mutex<(Wanted, Problems)>);

/// Each key as it is written in the settings, with what it is for.
pub type Wanted = Vec<(&'static str, String)>;

/// Register the keys the settings name in place of those before. Without calls only `cut` is of use.
/// Not with the engine locked: the main thread, which registers them, may be waiting for it.
pub fn follow(app: &AppHandle) -> Problems {
    let state = app.state::<Hotkeys>();
    let mut now = locked(&state.0);
    let wanted = wanted(&locked(&app.state::<Call>().engine).config);
    // Registered again a key held down would be let go of, so not at every change of a setting.
    if wanted == now.0 {
        return now.1.clone();
    }
    #[cfg(target_os = "linux")]
    if crate::portal::needed() {
        // Until the desktop has given them out, a talk key must not keep the microphone shut.
        locked(&app.state::<Call>().engine).talk_key(None);
        let _ = app.state::<Call>().wake.send(());
        let (mut keys, mut problems) = (Vec::new(), Problems::new());
        for (what, typed) in &wanted {
            match parsed(typed) {
                Ok(key) => keys.push((*what, key)),
                Err(why) => drop(problems.insert(what, why)),
            }
        }
        *now = (wanted.clone(), problems.clone());
        crate::portal::follow(app, wanted, keys);
        return problems;
    }
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    let mut problems = Problems::new();
    let mut talk = false;
    for (what, typed) in &wanted {
        let what = *what;
        let done = parsed(typed).and_then(|key| {
            keys.on_shortcut(key, move |app, _, event| pressed(app, what, event.state == ShortcutState::Pressed))
                .map_err(|_| "Another program has it, or it is set twice".to_string())
        });
        match done {
            Ok(()) => talk |= what == "talk",
            Err(why) => drop(problems.insert(what, why)),
        }
    }
    let call = app.state::<Call>();
    // A key that does not work must not keep the microphone shut.
    locked(&call.engine).talk_key(talk.then_some(false));
    let _ = call.wake.send(());
    *now = (wanted, problems.clone());
    problems
}

/// What was wrong with them.
pub fn problems(app: &AppHandle) -> Problems {
    locked(&app.state::<Hotkeys>().0).1.clone()
}

/// What the desktop said to the keys asked of it, a while after `follow`: the open settings show it. Nothing where
/// others are wanted by now.
#[cfg(target_os = "linux")]
pub fn answered(app: &AppHandle, asked: &Wanted, talk: bool, found: Problems) {
    use tauri::Emitter;
    let state = app.state::<Hotkeys>();
    let mut now = locked(&state.0);
    if now.0 != *asked {
        return;
    }
    now.1.extend(found);
    let call = app.state::<Call>();
    locked(&call.engine).talk_key(talk.then_some(false));
    let _ = call.wake.send(());
    let _ = app.emit("hotkeys", &now.1);
}

fn wanted(config: &Config) -> Wanted {
    let keys = &config.hotkeys;
    let voiced = plugin::is_on(config, "voice");
    [("cut", &keys.cut, true), ("mute", &keys.mute, voiced), ("talk", &keys.talk, voiced)]
        .into_iter()
        .filter(|(_, key, used)| *used && !key.trim().is_empty())
        .map(|(what, key, _)| (what, key.trim().to_string()))
        .collect()
}

/// A key as written in the settings. A letter alone, or with Shift, would be gone from every program.
fn parsed(typed: &str) -> Result<Shortcut, String> {
    use tauri_plugin_global_shortcut::Modifiers;
    let key: Shortcut = typed.parse().map_err(|_| "Not a key this app knows".to_string())?;
    let held = key.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER);
    let name = key.key.to_string();
    let spare = matches!(key.key, Code::Pause | Code::ScrollLock)
        || name.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    if held || spare {
        Ok(key)
    } else {
        Err(format!("Needs Ctrl, Alt or {}, or a function key", if cfg!(windows) { "Win" } else { "Super" }))
    }
}

pub fn pressed(app: &AppHandle, what: &str, down: bool) {
    let call = app.state::<Call>();
    {
        let mut engine = locked(&call.engine);
        match what {
            "talk" => engine.talk_key(Some(down)),
            "cut" if down => {
                let main = locked(&call.windows).get("main").copied();
                engine.cut_call(main);
            }
            "mute" if down => {
                let on = !engine.mic_on;
                Engine::set_mic(&mut engine, on);
            }
            _ => return,
        }
    }
    let _ = call.wake.send(());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_other_programs_need_is_refused() {
        for good in ["Ctrl+Shift+KeyM", "Alt+Digit1", "F9", "Shift+F13", "Pause", "Super+KeyJ"] {
            assert!(parsed(good).is_ok(), "{good}");
        }
        for bad in ["KeyA", "Shift+KeyA", "Space", "Escape", "Ctrl+", "nonsense"] {
            assert!(parsed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn without_calls_only_cutting_off_has_a_key() {
        let mut config = Config::default();
        assert!(wanted(&config).is_empty(), "none is set at first");
        config.hotkeys.cut = " F8 ".into();
        config.hotkeys.talk = "F9".into();
        assert_eq!(wanted(&config), [("cut", "F8".to_string()), ("talk", "F9".to_string())]);
        config.plugins.insert("voice".into(), false);
        assert_eq!(wanted(&config), [("cut", "F8".to_string())]);
    }
}
