//! Sync with calendar: gives a past meeting its calendar event, for one recorded
//! before the calendar was on, or one the lookup got wrong.
//!
//! The viewer asks for the events during the recording (`notes calendar --json`,
//! through Claude's Microsoft 365 connector, 20–30 seconds), shows them likeliest
//! first, and the one picked (or "Not a calendar meeting") is written to the
//! session's `event.json` as the scratchpad's Change does. The notes take the
//! event's title, unless they were renamed in the app. The page then offers to
//! write the notes again, so they use the names.
//!
//! The events found stay here, by meeting, so the page only sends back which
//! one: what goes in `event.json` is what the lookup returned.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::meetings::{busy, changed, store};
use crate::recorder::sidecar;

/// Per meeting: None while its lookup runs, then what it found.
#[derive(Default)]
pub struct Syncing(Mutex<HashMap<String, Option<Found>>>);

struct Found {
    at: String,
    events: Vec<Value>,
}

/// One event the page offers.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    title: String,
    start: String,
    end: String,
    teams: bool,
    organizer: Option<String>,
    /// Others invited, the organizer included.
    people: usize,
    /// The meeting's event now.
    current: bool,
}

/// What a pick did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Synced {
    /// The notes' new title, when it changed.
    retitled: Option<String>,
    /// Kept the title the user gave it.
    kept_rename: bool,
    /// Why the title couldn't change (say, a file of that name exists).
    problem: Option<String>,
    /// It has a transcript, so the notes can be written again with the names.
    can_regenerate: bool,
}

/// Looks up the calendar events during a meeting's recording, likeliest first.
#[tauri::command]
pub async fn calendar_events(app: AppHandle, id: String) -> Result<Vec<Choice>, String> {
    let store = store();
    let session = store.session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't sync it yet. {why}"));
    }
    let meeting = store.meeting(&id, None);
    let state = app.state::<Syncing>();
    {
        let mut syncing = state.0.lock().unwrap();
        if matches!(syncing.get(&id), Some(None)) {
            return Err("Already looking at your calendar for this meeting.".into());
        }
        syncing.insert(id.clone(), None);
    }
    let at = meeting.started_at.clone();
    let mut args = vec!["calendar".to_string(), "--json".into(), "--from".into(), at.clone(), "--at".into(), at.clone()];
    if let Some(stop) = meeting.stopped_at.filter(|s| *s > at) {
        args.extend(["--to".into(), stop]);
    }
    let result = tauri::async_runtime::spawn_blocking(move || lookup(&args)).await.map_err(|e| e.to_string()).and_then(|r| r);
    let mut syncing = state.0.lock().unwrap();
    let events = match result {
        Ok(events) => events,
        Err(e) => {
            syncing.remove(&id);
            return Err(e);
        }
    };
    let now = store::event::read(&session);
    let choices = events
        .iter()
        .map(|e| {
            let text = |k: &str| e[k].as_str().unwrap_or_default().to_string();
            let title = text("title");
            Choice {
                current: now.as_ref().is_some_and(|n| n.title == title.split_whitespace().collect::<Vec<_>>().join(" ") && n.start == text("start")),
                start: text("start"),
                end: text("end"),
                teams: e["teams"].as_bool().unwrap_or(false),
                organizer: e["organizer"]["name"].as_str().map(str::to_string).filter(|n| !n.trim().is_empty()),
                people: e["attendees"].as_array().map_or(0, Vec::len),
                title,
            }
        })
        .collect();
    syncing.insert(id, Some(Found { at, events }));
    Ok(choices)
}

/// `notes calendar --json`: the events in the order Sync offers them.
fn lookup(args: &[String]) -> Result<Vec<Value>, String> {
    let output = Command::new(sidecar()?)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("can't run notes calendar: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    let reply: Value = serde_json::from_str(last).map_err(|_| format!("notes calendar exited with {}", output.status))?;
    if reply["ok"].as_bool() != Some(true) {
        return Err(reply["error"].as_str().unwrap_or("The calendar lookup failed.").to_string());
    }
    let events = reply["events"].as_array().cloned().unwrap_or_default();
    let ranked = reply["ranked"].as_array().cloned().unwrap_or_default();
    Ok(ranked.iter().filter_map(|i| events.get(i.as_u64()? as usize).cloned()).collect())
}

/// The meeting is `choice` of the events found, or with None, not a calendar meeting.
#[tauri::command]
pub fn sync_meeting(app: AppHandle, id: String, choice: Option<usize>) -> Result<Synced, String> {
    let store = store();
    let session = store.session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't sync it yet. {why}"));
    }
    let found = match app.state::<Syncing>().0.lock().unwrap().remove(&id) {
        Some(Some(found)) => found,
        _ => return Err("Look at the calendar again: the events found are gone.".into()),
    };
    let event = match choice {
        Some(i) => found.events.get(i).cloned().ok_or("That meeting isn't one of the events found.")?,
        None => Value::Null,
    };
    let document = json!({
        "version": 1, "at": found.at, "event": event, "picked_by": "you", "ambiguous": false, "choices": found.events,
    });
    store::event::write(&session, &document).inspect_err(|e| eprintln!("minutely: {e}"))?;

    let mut synced = Synced { retitled: None, kept_rename: false, problem: None, can_regenerate: false };
    let titled = store::event::read(&session).filter(|e| !e.untitled());
    if let (Some(event), Some(_)) = (titled, store.meeting_file(&id)) {
        let title = store.meeting(&id, store.meeting_file(&id).as_deref()).title;
        if store.renamed(&id).is_some() {
            synced.kept_rename = title.as_deref() != Some(event.title.as_str());
        } else if title.as_deref() != Some(event.title.as_str()) {
            match store.set_title(&id, &event.title) {
                Ok(_) => synced.retitled = Some(event.title),
                Err(e) => synced.problem = Some(e),
            }
        }
    }
    synced.can_regenerate = std::fs::read_to_string(session.join("transcript.txt")).is_ok_and(|t| !t.trim().is_empty());
    changed(&app);
    Ok(synced)
}
