//! The Phone page: the server phones connect to (`roundtable::remote`), and who may. What a phone
//! may do is in `roundtable::door`.

use crate::{Call, locked, said};
use roundtable::door::Phones;
use roundtable::plugin;
use roundtable::remote::{Remote, Shown};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

/// Have the server follow the settings. Not on the thread that asks: phones that are cut off are
/// waited for a moment, and need the engine.
pub fn follow(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let phone = {
            let call = app.state::<Call>();
            let engine = locked(&call.engine);
            plugin::is_on(&engine.config, "phone").then(|| engine.config.phone.clone())
        };
        app.state::<Remote>().serve(phone.as_ref());
    });
}

/// What the Phone page shows.
#[tauri::command]
pub fn phones(remote: State<Remote>) -> Shown {
    remote.shown()
}

/// Show a code to pair a phone with, or put it away.
#[tauri::command(async)]
pub fn phone_pair(call: State<Call>, remote: State<Remote>, on: bool) -> Result<(), String> {
    call.needs("phone")?;
    if on {
        return said(remote.pair());
    }
    remote.unpair();
    Ok(())
}

/// Let the phone that waits in, or not.
#[tauri::command]
pub fn phone_allow(call: State<Call>, remote: State<Remote>, yes: bool) -> Result<(), String> {
    call.needs("phone")?;
    remote.allow(yes);
    Ok(())
}

/// The phone that asks for the servers' keys, if one does: the question's number, and its name.
#[tauri::command]
pub fn phone_keys_asked(phones: State<Arc<Phones>>) -> Option<(u64, String)> {
    phones.keys_asked()
}

/// Let it have them this once, or not.
#[tauri::command]
pub fn phone_keys(call: State<Call>, phones: State<Arc<Phones>>, number: u64, yes: bool) -> Result<(), String> {
    call.needs("phone")?;
    phones.allow_keys(number, yes);
    Ok(())
}

/// Whether a phone may start work handed to a code agent.
#[tauri::command(async)]
pub fn phone_tasks(call: State<Call>, remote: State<Remote>, id: u64, on: bool) -> Result<(), String> {
    call.needs("phone")?;
    said(remote.let_run(id, on))
}

/// Whether a phone may change the app's settings.
#[tauri::command(async)]
pub fn phone_settings(call: State<Call>, remote: State<Remote>, id: u64, on: bool) -> Result<(), String> {
    call.needs("phone")?;
    said(remote.let_set(id, on))
}

#[tauri::command(async)]
pub fn phone_forget(remote: State<Remote>, id: u64) -> Result<(), String> {
    said(remote.forget(id))
}
