//! The scratchpad: a small window that stays on top while recording, for your own
//! bullets. It opens only from the menu ("Open scratchpad"). The page keeps the
//! bullets and sends the whole list on every change; this side writes it to the
//! session's `bullets.md`, so a crash loses nothing.
//!
//! The page only knows the session by its folder name, never a path, and can
//! only write while that session is still recording.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::recorder::Recorder;

pub(crate) const LABEL: &str = "scratchpad";
const SIZE: (f64, f64) = (340.0, 380.0);

/// What the page needs to know about the recording.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// The session folder's name, e.g. 2026-12-14_173105.
    id: String,
    /// Time since the recording started, so the page can run its own clock.
    elapsed_ms: u64,
}

fn current(app: &AppHandle) -> Option<Session> {
    let (path, elapsed) = app.state::<Recorder>().session_clock()?;
    Some(Session {
        id: path.file_name()?.to_string_lossy().into_owned(),
        elapsed_ms: elapsed.as_millis() as u64,
    })
}

/// A recording started. The window stays closed unless opened from the menu,
/// but one left over from an earlier meeting is told to start afresh.
pub fn begin(app: &AppHandle) {
    let _ = app.emit_to(LABEL, "scratchpad-session", current(app));
}

/// "Open scratchpad" in the menu. A new window asks for the session when its page loads.
pub fn show(app: &AppHandle) -> tauri::Result<()> {
    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => {
            let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(format!("index.html#{LABEL}").into()))
                .title("Scratchpad")
                .inner_size(SIZE.0, SIZE.1)
                .min_inner_size(260.0, 200.0)
                .always_on_top(true)
                .visible_on_all_workspaces(true)
                .minimizable(false);
            // Top right of the main screen, under the menu bar, out of the way of the call.
            if let Some(monitor) = app.primary_monitor()? {
                let scale = monitor.scale_factor();
                let width = monitor.size().width as f64 / scale;
                builder = builder.position(width - SIZE.0 - 16.0, 40.0);
            }
            builder.build()?
        }
    };
    #[cfg(target_os = "macos")]
    app.show()?;
    window.show()?;
    window.set_focus()?;
    let _ = app.emit_to(LABEL, "scratchpad-session", current(app));
    Ok(())
}

/// The recording ended: hide the window and tell the page there's nothing to write to.
pub fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
        let _ = app.emit_to(LABEL, "scratchpad-session", None::<Session>);
    }
}

#[tauri::command]
pub fn scratchpad_session(app: AppHandle) -> Option<Session> {
    current(&app)
}

/// Writes the bullets, replacing what was there. Refused once the recording has ended,
/// or if the page still thinks it's in an older one.
#[tauri::command]
pub fn save_bullets(app: AppHandle, id: String, text: String) -> Result<(), String> {
    let Some((session, _)) = app.state::<Recorder>().session_clock() else {
        return Err("the recording has ended".into());
    };
    if session.file_name().is_none_or(|name| name.to_string_lossy() != id) {
        return Err("that recording has ended".into());
    }
    // Write a temporary file and rename it, so bullets.md is never half written.
    let tmp = session.join(".bullets.md.tmp");
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, session.join("bullets.md")))
        .map_err(|e| {
            eprintln!("minutely: can't save bullets: {e}");
            format!("can't save: {e}")
        })
}
