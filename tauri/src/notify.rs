//! The desktop's own notifications of what `roundtable::news` finds, while no window of the app has the
//! focus. Sent from here alone: the page has no part in them.

#[cfg(target_os = "linux")]
#[path = "notify/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "notify/windows.rs"]
mod system;

use crate::show;
use roundtable::news::News;
use std::sync::OnceLock;
use tauri::AppHandle;

pub use system::in_front;

/// Tell of these. Not asked for while the user is at one of the app's windows.
pub fn tell(app: &AppHandle, news: Vec<News>) {
    static KNOWN: OnceLock<()> = OnceLock::new();
    KNOWN.get_or_init(|| {
        if let Err(e) = system::introduce(app) {
            eprintln!("notifications: {e:#}");
        }
    });
    for News { id, title, what, .. } in news {
        let to = app.clone();
        // On a thread of its own: Windows waits for the answer, and a window takes a while to make.
        let clicked = move || {
            let app = to.clone();
            std::thread::spawn(move || id.map(|id| show(&app, Some(id), None)));
        };
        if let Err(e) = system::send(app, &title, &what.told(), clicked) {
            eprintln!("notifications: {e:#}");
        }
    }
}
