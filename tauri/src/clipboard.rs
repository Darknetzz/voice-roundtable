//! Linux: the picture on the clipboard. The web view there tells the page of a paste, but gives it no picture.

use gtk::{Clipboard, gdk};
use std::sync::mpsc;
use std::time::Duration;
use tauri::AppHandle;

/// The picture as a file, a PNG as it was put there and any other made one. Waits for the program that has it, so
/// never call it on the main thread, which GTK asks on.
pub fn picture(app: &AppHandle) -> anyhow::Result<Option<Vec<u8>>> {
    let (send, picture) = mpsc::channel();
    app.run_on_main_thread(move || {
        Clipboard::get(&gdk::SELECTION_CLIPBOARD).request_contents(
            &gdk::Atom::intern("image/png"),
            move |from, png| {
                let png = png.data();
                if !png.is_empty() {
                    let _ = send.send(Ok(Some(png)));
                    return;
                }
                from.request_image(move |_, image| {
                    let _ = send.send(image.map(|image| image.save_to_bufferv("png", &[])).transpose());
                });
            },
        );
    })?;
    Ok(picture.recv_timeout(Duration::from_secs(10))??)
}
