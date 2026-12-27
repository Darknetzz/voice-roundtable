//! Through the desktop's notification service, over D-Bus.

use crate::desktop;
use notify_rust::{Hint, Notification};
use tauri::{AppHandle, Manager};

/// One of the app's windows has the focus.
pub fn in_front(app: &AppHandle) -> bool {
    app.webview_windows().values().any(|window| window.is_focused().unwrap_or(false))
}

/// Show one, and call `clicked` when it is clicked.
pub fn send(app: &AppHandle, title: &str, what: &str, clicked: impl Fn() + Send + 'static) -> anyhow::Result<()> {
    let logo = desktop::logo(app)?;
    let shown = Notification::new()
        .appname("Voice Roundtable")
        .summary(title)
        .body(&plain(what))
        .icon(&logo.to_string_lossy())
        .hint(Hint::DesktopEntry(app.config().identifier.clone()))
        .hint(Hint::SuppressSound(true))
        // The one a click on the notification itself stands for.
        .action("default", "Open")
        .show()?;
    // Waits until it is clicked or gone.
    std::thread::spawn(move || {
        shown.wait_for_action(|action| {
            if action == "default" {
                clicked();
            }
        });
    });
    Ok(())
}

pub fn introduce(app: &AppHandle) -> anyhow::Result<()> {
    desktop::introduce(app)
}

/// The text of a notification may hold markup: this has none.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn a_name_is_no_markup() {
        assert_eq!(plain("<b>Ada</b> & Bo"), "&lt;b&gt;Ada&lt;/b&gt; &amp; Bo");
    }
}
