//! The dictation pill (milestone 7, step 4): a small dark capsule at the bottom
//! centre of the screen with the pointer, showing a waveform while listening and
//! dots while transcribing. It never takes focus (the paste must go to the app
//! you were in) and clicks go through it.

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub(crate) const LABEL: &str = "pill";
const SIZE: (f64, f64) = (132.0, 40.0);
/// Above the bottom of the screen's usable area (the Dock).
const MARGIN: f64 = 72.0;

/// Makes the window, hidden, so the first dictation doesn't wait for a webview.
pub(crate) fn create(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(format!("index.html#{LABEL}").into()))
        .title("Dictation")
        .inner_size(SIZE.0, SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build();
    match built {
        Ok(window) => {
            let _ = window.set_ignore_cursor_events(true);
        }
        Err(e) => eprintln!("minutely: dictation: can't make the pill: {e}"),
    }
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

/// Shows it on the screen with the pointer. Called from any thread.
pub(crate) fn show(app: &AppHandle) {
    let Some(window) = window(app) else { return };
    if window.is_visible().unwrap_or(false) {
        return;
    }
    if let Ok(cursor) = app.cursor_position() {
        if let Ok(Some(monitor)) = app.monitor_from_point(cursor.x, cursor.y) {
            let scale = monitor.scale_factor();
            let area = monitor.work_area();
            let x = area.position.x as f64 + (area.size.width as f64 - SIZE.0 * scale) / 2.0;
            let y = area.position.y as f64 + area.size.height as f64 - (SIZE.1 + MARGIN) * scale;
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = window.show();
}

pub(crate) fn hide(app: &AppHandle) {
    if let Some(window) = window(app) {
        let _ = window.hide();
    }
}

/// The status and mic level, for the page.
pub(crate) fn update(app: &AppHandle, event: impl serde::Serialize + Clone) {
    let _ = app.emit_to(LABEL, "dictation", event);
}
