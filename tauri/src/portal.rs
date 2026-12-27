//! Hotkeys under Wayland. No program sees the keys of another there: the desktop gives them out, through its portal's
//! `GlobalShortcuts`, asks the user first, and may let them pick other keys.

use crate::hotkeys::{self, Problems, Wanted};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use futures_util::future::{AbortHandle, AbortRegistration, Abortable};
use futures_util::stream::select;
use std::sync::{Mutex, PoisonError};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

/// Whether hotkeys have to be asked of the desktop: also for a window drawn through X, whose keys end at the windows
/// of X.
pub fn needed() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// Ask for these keys in place of those before. What comes of it goes to `hotkeys::answered`: the desktop may ask
/// the user, so it is not waited for.
pub fn follow(app: &AppHandle, wanted: Wanted, keys: Vec<(&'static str, Shortcut)>) {
    static BEFORE: Mutex<Option<AbortHandle>> = Mutex::new(None);
    let mut before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(before) = before.take() {
        before.abort();
    }
    if keys.is_empty() {
        return;
    }
    let (stopped, stop) = AbortHandle::new_pair();
    *before = Some(stopped);
    let app = app.clone();
    std::thread::spawn(move || {
        let Err(why) = pollster::block_on(serve(&app, &wanted, &keys, stop)) else { return };
        eprintln!("hotkeys: {why}");
        let why = "This desktop gives apps no hotkeys under Wayland".to_string();
        let problems: Problems = keys.iter().map(|(what, _)| (*what, why.clone())).collect();
        hotkeys::answered(&app, &wanted, false, problems);
    });
}

async fn serve(
    app: &AppHandle,
    wanted: &Wanted,
    keys: &[(&'static str, Shortcut)],
    stop: AbortRegistration,
) -> ashpd::Result<()> {
    // Some desktops give keys only to an app they know by name. Refused once it has been said, and by older portals.
    if let Ok(name) = app.config().identifier.as_str().try_into() {
        let _ = ashpd::register_host_app(name).await;
    }
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let work = async {
        let down = portal.receive_activated().await?.map(|key| (key.shortcut_id().to_string(), true));
        let up = portal.receive_deactivated().await?.map(|key| (key.shortcut_id().to_string(), false));
        let asked: Vec<NewShortcut> = keys
            .iter()
            .map(|(what, key)| NewShortcut::new(*what, about(what)).preferred_trigger(trigger(key).as_deref()))
            .collect();
        let given = portal.bind_shortcuts(&session, &asked, None, Default::default()).await?.response();
        let (mut problems, mut talk) = (Problems::new(), false);
        for (what, key) in keys {
            let given = given.as_ref().ok().and_then(|given| given.shortcuts().iter().find(|one| one.id() == *what));
            let Some(given) = given else {
                problems.insert(what, "The desktop did not give this key".into());
                continue;
            };
            talk |= *what == "talk";
            let is = given.trigger_description();
            if is.trim().is_empty() {
                problems.insert(what, "Pick the key in your desktop's settings".into());
            } else if trigger(key).is_none_or(|key| !same(&key, is)) {
                problems.insert(what, format!("Your desktop has it as {is}: change it in its settings"));
            }
        }
        hotkeys::answered(app, wanted, talk, problems);
        let mut pressed = std::pin::pin!(select(down, up));
        while let Some((what, down)) = pressed.next().await {
            if keys.iter().any(|(known, _)| *known == what) {
                hotkeys::pressed(app, &what, down);
            }
        }
        Err(ashpd::Error::NoResponse)
    };
    let done = Abortable::new(work, stop).await;
    let _ = session.close().await;
    // Stopped, for other keys.
    done.unwrap_or(Ok(()))
}

/// What a key does, as the desktop shows it.
fn about(what: &str) -> &'static str {
    match what {
        "cut" => "Cut off who is speaking",
        "mute" => "Microphone on or off",
        _ => "Talk while held",
    }
}

/// A key as the portal has it, such as `CTRL+SHIFT+m`: its names of keys are those of xkbcommon. None for one that has
/// no name here: the user then picks it in the desktop's dialog.
fn trigger(key: &Shortcut) -> Option<String> {
    let code = key.key.to_string();
    let name = match key.key {
        Code::ScrollLock => "Scroll_Lock".to_string(),
        Code::Pause => "Pause".into(),
        Code::Space => "space".into(),
        Code::Enter => "Return".into(),
        Code::Tab => "Tab".into(),
        Code::Backspace => "BackSpace".into(),
        Code::Insert => "Insert".into(),
        Code::Delete => "Delete".into(),
        Code::Home => "Home".into(),
        Code::End => "End".into(),
        Code::PageUp => "Page_Up".into(),
        Code::PageDown => "Page_Down".into(),
        Code::Minus => "minus".into(),
        Code::Equal => "equal".into(),
        Code::Comma => "comma".into(),
        Code::Period => "period".into(),
        Code::Slash => "slash".into(),
        Code::Backslash => "backslash".into(),
        Code::Semicolon => "semicolon".into(),
        Code::Quote => "apostrophe".into(),
        Code::Backquote => "grave".into(),
        Code::BracketLeft => "bracketleft".into(),
        Code::BracketRight => "bracketright".into(),
        Code::ArrowUp => "Up".into(),
        Code::ArrowDown => "Down".into(),
        Code::ArrowLeft => "Left".into(),
        Code::ArrowRight => "Right".into(),
        _ => {
            let letter = code.strip_prefix("Key").or(code.strip_prefix("Digit")).filter(|rest| rest.len() == 1);
            let function = code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
            letter.map(str::to_lowercase).or(function.then_some(code))?
        }
    };
    let held = [
        (Modifiers::CONTROL, "CTRL"),
        (Modifiers::ALT, "ALT"),
        (Modifiers::SHIFT, "SHIFT"),
        (Modifiers::SUPER, "LOGO"),
    ];
    let held = held.into_iter().filter(|(held, _)| key.mods.contains(*held)).map(|(_, name)| name.to_string());
    Some(held.chain([name]).collect::<Vec<_>>().join("+"))
}

/// Whether a key as a desktop describes it, such as `Press <Control><Shift>m`, is the one asked for.
fn same(trigger: &str, described: &str) -> bool {
    let parts = |text: &str| {
        let text = text.to_lowercase().replace(['<', '>', '+'], " ").replace("scroll lock", "scroll_lock");
        let mut parts: Vec<String> = text
            .split_whitespace()
            .filter(|part| *part != "press")
            .map(|part| match part {
                "control" | "primary" => "ctrl".into(),
                "super" | "meta" | "win" => "logo".into(),
                part => part.to_string(),
            })
            .collect();
        parts.sort();
        parts
    };
    parts(trigger) == parts(described)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_written_as_the_portal_has_it() {
        for (typed, portal) in [
            ("Ctrl+Shift+KeyM", Some("CTRL+SHIFT+m")),
            ("Alt+Digit1", Some("ALT+1")),
            ("F9", Some("F9")),
            ("Super+ArrowUp", Some("LOGO+Up")),
            ("ScrollLock", Some("Scroll_Lock")),
            ("Ctrl+Comma", Some("CTRL+comma")),
            ("Ctrl+Numpad1", None),
        ] {
            assert_eq!(trigger(&typed.parse().unwrap()).as_deref(), portal, "{typed}");
        }
    }

    #[test]
    fn a_desktops_words_for_a_key_are_known() {
        assert!(same("CTRL+SHIFT+m", "Press <Control><Shift>m") && same("LOGO+Up", "Meta+Up"));
        assert!(same("CTRL+SHIFT+m", "Shift+Ctrl+M") && !same("F9", "F10"));
    }
}
