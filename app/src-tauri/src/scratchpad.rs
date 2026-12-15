//! The scratchpad: a small window that stays on top while recording, for your own
//! bullets. It opens only from the menu ("Open scratchpad"). The page keeps the
//! bullets and sends the whole list on every change; this side writes it to the
//! session's `bullets.md`, so a crash loses nothing.
//!
//! The page only knows the session by its folder name, never a path, and can
//! only write while that session is still recording.
//!
//! It also shows the calendar meeting the recording belongs to, with Change to
//! pick another of the events around then or "Not a calendar meeting". A change
//! rewrites the session's `event.json` the same way as the bullets.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::recorder::{Calendar, EventFile, Recorder};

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
    /// None when "Use my calendar" is off.
    meeting: Option<Meeting>,
}

/// The calendar meeting, as the page shows it.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    /// The lookup is still running.
    looking: bool,
    /// The meeting's title, if it's a calendar meeting.
    title: Option<String>,
    /// Which of `choices` it is.
    chosen: Option<usize>,
    /// You picked it (or picked "Not a calendar meeting").
    by_you: bool,
    /// More than one meeting is on: the page asks which.
    ambiguous: bool,
    /// Why there's no calendar for this recording.
    error: Option<String>,
    choices: Vec<Choice>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    title: String,
    start: String,
    end: String,
    teams: bool,
    /// Others invited, the organizer included.
    people: usize,
}

fn meeting(calendar: Calendar) -> Option<Meeting> {
    match calendar {
        Calendar::Off => None,
        Calendar::Looking => Some(Meeting { looking: true, ..Meeting::default() }),
        Calendar::Ready(file) => Some(Meeting {
            looking: false,
            title: file.event.as_ref().map(|e| e.title.clone()),
            chosen: file.event.as_ref().and_then(|e| file.choices.iter().position(|c| c == e)),
            by_you: file.picked_by.as_deref() == Some("you"),
            ambiguous: file.ambiguous && file.event.is_none(),
            error: file.error,
            choices: file
                .choices
                .into_iter()
                .map(|c| Choice { people: c.attendees.len(), title: c.title, start: c.start, end: c.end, teams: c.teams })
                .collect(),
        }),
    }
}

fn current(app: &AppHandle) -> Option<Session> {
    let recorder = app.state::<Recorder>();
    let (path, elapsed) = recorder.session_clock()?;
    Some(Session {
        id: path.file_name()?.to_string_lossy().into_owned(),
        elapsed_ms: elapsed.as_millis() as u64,
        meeting: meeting(recorder.calendar()),
    })
}

/// A recording started. The window stays closed unless opened from the menu,
/// but one left over from an earlier meeting is told to start afresh.
pub fn begin(app: &AppHandle) {
    let _ = app.emit_to(LABEL, "scratchpad-session", current(app));
}

/// The calendar lookup ended, or the meeting was changed.
pub fn update(app: &AppHandle) {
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

/// The recording's folder, if the page's `id` is still the one recording.
fn recording(app: &AppHandle, id: &str) -> Result<std::path::PathBuf, String> {
    let Some((session, _)) = app.state::<Recorder>().session_clock() else {
        return Err("the recording has ended".into());
    };
    if session.file_name().is_none_or(|name| name.to_string_lossy() != id) {
        return Err("that recording has ended".into());
    }
    Ok(session)
}

/// Change: the meeting is `choices[choice]`, or with None, not a calendar meeting.
/// Rewrites event.json, keeping the choices, through a temporary file and a rename.
#[tauri::command]
pub fn choose_meeting(app: AppHandle, id: String, choice: Option<usize>) -> Result<Option<Session>, String> {
    let session = recording(&app, &id)?;
    let file = session.join("event.json");
    let mut doc: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({ "version": 1, "choices": [] }));
    let event = match choice {
        Some(i) => doc["choices"].get(i).cloned().ok_or("that meeting isn't one of the choices")?,
        None => serde_json::Value::Null,
    };
    doc["event"] = event;
    doc["picked_by"] = "you".into();
    doc["ambiguous"] = false.into();
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n";
    let tmp = session.join(".event.json.tmp");
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &file)).map_err(|e| {
        eprintln!("minutely: can't save event.json: {e}");
        format!("can't save: {e}")
    })?;
    let parsed: EventFile = serde_json::from_value(doc).map_err(|e| e.to_string())?;
    app.state::<Recorder>().set_calendar(Calendar::Ready(parsed));
    update(&app);
    Ok(current(&app))
}

/// Writes the bullets, replacing what was there. Refused once the recording has ended,
/// or if the page still thinks it's in an older one.
#[tauri::command]
pub fn save_bullets(app: AppHandle, id: String, text: String) -> Result<(), String> {
    let session = recording(&app, &id)?;
    // Write a temporary file and rename it, so bullets.md is never half written.
    let tmp = session.join(".bullets.md.tmp");
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, session.join("bullets.md")))
        .map_err(|e| {
            eprintln!("minutely: can't save bullets: {e}");
            format!("can't save: {e}")
        })
}
