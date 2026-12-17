//! The notes window: past meetings and what each one has (notes, transcript,
//! bullets), the actions on a meeting, and search.
//!
//! The files and the index are `crates/store`, shared with `minutely-mcp`. This
//! adds what only the app knows (recording, queued, being written) and keeps the
//! index current: after anything the app does, and when files change on disk.
//!
//! The page knows a meeting only by its session folder's name (its id), never a path.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use notify_debouncer_mini::{new_debouncer, notify::RecursiveMode, DebounceEventResult, DebouncedEventBatch, Debouncer};
use serde::Serialize;
use store::{Contents, Hit, Index, Meeting, MeetingActions, Status, Store};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::jobs::{self, Job, Jobs, Problem, Stage};
use crate::recorder::{sidecar, Recorder};

const LABEL: &str = "notes";

/// The meeting to show once the window's page asks for it (a new window isn't listening yet).
#[derive(Default)]
pub struct Requested(Mutex<Option<Request>>);

#[derive(Clone, Serialize)]
pub struct Request {
    /// None: My actions.
    id: Option<String>,
    /// The tab to open it on; its notes when not given.
    tab: Option<&'static str>,
}

/// The search index (None if it couldn't be opened), and the watcher that keeps it current.
pub struct Search {
    index: Mutex<Option<Index>>,
    _watcher: Mutex<Option<Debouncer<notify_debouncer_mini::notify::RecommendedWatcher>>>,
}

/// Where the meetings are: the notes folder from the settings (as the CLI reads it), and the sessions.
pub fn store() -> Store {
    Store::locate()
}

/// Opens the index, brings it up to date in the background, and watches the folders.
pub fn init(app: &AppHandle) {
    let index = match Index::open(&store::index_path()) {
        Ok(index) => Some(index),
        Err(e) => {
            eprintln!("minutely: {e}");
            None
        }
    };
    app.manage(Search { index: Mutex::new(index), _watcher: Mutex::new(watch(app)) });
    let app = app.clone();
    std::thread::spawn(move || {
        if reconcile(&app) > 0 {
            let _ = app.emit_to(LABEL, "meetings-changed", ());
        }
    });
}

/// Brings the index in line with the files. Returns how many meetings changed.
fn reconcile(app: &AppHandle) -> usize {
    let search = app.state::<Search>();
    let mut index = search.index.lock().unwrap();
    let Some(index) = index.as_mut() else { return 0 };
    match index.reconcile(&store()) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("minutely: {e}");
            0
        }
    }
}

/// Watches the notes and sessions folders, so edits made outside the app (an
/// editor, Finder, the CLI) reach the index and the list.
fn watch(app: &AppHandle) -> Option<Debouncer<notify_debouncer_mini::notify::RecommendedWatcher>> {
    let handle = app.clone();
    let debouncer = new_debouncer(Duration::from_secs(1), move |result: DebounceEventResult| {
        // Audio and logs change all through a recording and aren't indexed.
        // A rescan means events were missed, so anything may have changed.
        let relevant = match result {
            Ok(DebouncedEventBatch::Events(events)) => {
                events.iter().any(|e| e.path.extension().is_none_or(|x| x != "wav" && x != "log"))
            }
            Ok(_) => true,
            Err(_) => false,
        };
        if relevant && reconcile(&handle) > 0 {
            let _ = handle.emit_to(LABEL, "meetings-changed", ());
        }
    });
    let mut debouncer = match debouncer {
        Ok(d) => d,
        Err(e) => {
            eprintln!("minutely: can't watch the meeting folders: {e}");
            return None;
        }
    };
    let store = store();
    for (dir, mode) in [(&store.notes, RecursiveMode::NonRecursive), (&store.sessions, RecursiveMode::Recursive)] {
        let _ = std::fs::create_dir_all(dir);
        if let Err(e) = debouncer.watcher().watch(dir, mode) {
            eprintln!("minutely: can't watch {}: {e}", dir.display());
        }
    }
    Some(debouncer)
}

/// Opens the notes window, on a meeting if one is given.
pub fn open(app: &AppHandle, session: Option<&Path>) {
    show(app, session.and_then(|s| request(s, None)));
}

/// Opens the notes window on a meeting, on one of its tabs.
pub fn open_tab(app: &AppHandle, session: &Path, tab: &'static str) {
    show(app, request(session, Some(tab)));
}

/// Opens the notes window on My actions.
pub fn open_actions(app: &AppHandle) {
    show(app, Some(Request { id: None, tab: None }));
}

fn request(session: &Path, tab: Option<&'static str>) -> Option<Request> {
    session.file_name().map(|n| Request { id: Some(n.to_string_lossy().into_owned()), tab })
}

/// Opens the notes window, on what's asked for if anything is.
fn show(app: &AppHandle, request: Option<Request>) {
    if let Some(request) = &request {
        *app.state::<Requested>().0.lock().unwrap() = Some(request.clone());
    }
    if let Err(e) = crate::show_window(app, LABEL, "Minutely Notes", (980.0, 660.0)) {
        eprintln!("minutely: can't open the notes window: {e}");
        return;
    }
    if let Some(request) = request {
        let _ = app.emit_to(LABEL, "select-meeting", request);
    }
}

/// An old "notes:<file>" notification: open the window on the file's meeting, or the file itself.
pub fn open_file_or_window(app: &AppHandle, file: &Path) {
    match store::read_header(file).and_then(|h| h.session) {
        Some(session) => open(app, Some(Path::new(&session))),
        None => {
            if let Err(e) = app.opener().open_path(file.to_string_lossy(), None::<&str>) {
                eprintln!("minutely: can't open {}: {e}", file.display());
            }
        }
    }
}

/// The notes folder setting changed: watch the new folder and re-index. Meetings
/// whose files stay in the old folder are still found through `meeting-file.txt`.
pub fn folders_changed(app: &AppHandle) {
    let search = app.state::<Search>();
    *search._watcher.lock().unwrap() = None; // stop the old watcher first
    *search._watcher.lock().unwrap() = watch(app);
    changed(app);
}

/// Something about the meetings changed: update the index and tell the notes
/// window to reload. Any thread.
pub fn changed(app: &AppHandle) {
    reconcile(app);
    let _ = app.emit_to(LABEL, "meetings-changed", ());
}

// MARK: reading

/// Everything the viewer shows for one meeting.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    #[serde(flatten)]
    contents: Contents,
    /// The last job's failure, if the notes haven't been written since.
    problem: Option<Problem>,
    /// The audio is still there, so a missing transcript can be made again.
    has_audio: bool,
}

/// Adds what only the app knows: recording, or a job queued or running.
fn live(app: &AppHandle, store: &Store, meeting: &mut Meeting) {
    let session = store.sessions.join(&meeting.id);
    if app.state::<Recorder>().session_clock().is_some_and(|(s, _)| s == session) {
        meeting.status = Status::Recording;
    } else if let Some(stage) = app.state::<Jobs>().stage(&session) {
        meeting.status = match stage {
            Stage::Queued => Status::Queued,
            Stage::Transcribing => Status::Transcribing,
            Stage::TellingVoices => Status::TellingVoices,
            Stage::Writing => Status::Writing,
        };
    }
}

/// Every session, newest first.
#[tauri::command]
pub fn list_meetings(app: AppHandle) -> Vec<Meeting> {
    let store = store();
    let mut meetings = store.list();
    for meeting in &mut meetings {
        live(&app, &store, meeting);
    }
    meetings
}

#[tauri::command]
pub fn get_meeting(app: AppHandle, id: String) -> Result<MeetingDetail, String> {
    let store = store();
    let mut contents = store.contents(&id)?;
    live(&app, &store, &mut contents.meeting);
    let session = store.sessions.join(&id);
    let jobs = app.state::<Jobs>();
    let problem = jobs.problem(&session);
    if jobs.mark_seen(&session) {
        crate::refresh_tray(&app);
    }
    let has_audio = store::has_audio(&session);
    Ok(MeetingDetail { contents, problem, has_audio })
}

/// The meeting asked for by a notification or the menu, once.
#[tauri::command]
pub fn requested_meeting(app: AppHandle) -> Option<Request> {
    app.state::<Requested>().0.lock().unwrap().take()
}

/// What the notes say the user took on, from every meeting.
#[tauri::command]
pub fn my_actions(app: AppHandle) -> Vec<MeetingActions> {
    store().my_actions(&crate::settings::user_names(&app))
}

/// Meetings matching what was typed, most relevant first.
#[tauri::command]
pub fn search_meetings(app: AppHandle, query: String) -> Result<Vec<Hit>, String> {
    let search = app.state::<Search>();
    let index = search.index.lock().unwrap();
    index.as_ref().ok_or("Search isn't available: the index couldn't be opened.")?.search(&query)
}

// MARK: actions

/// Whether the meeting is being recorded or has a job queued or running.
pub fn busy(app: &AppHandle, session: &Path) -> Option<&'static str> {
    if app.state::<Recorder>().session_clock().is_some_and(|(s, _)| s == session) {
        Some("It's still recording.")
    } else if app.state::<Jobs>().stage(session).is_some() {
        Some("Its notes are being written.")
    } else {
        None
    }
}

#[tauri::command]
pub fn open_in_editor(app: AppHandle, id: String) -> Result<(), String> {
    let store = store();
    store.session(&id)?;
    let file = store.meeting_file(&id).ok_or("This meeting has no notes file.")?;
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Sets the notes' `# ` title and renames the file to match.
#[tauri::command]
pub fn rename_meeting(app: AppHandle, id: String, title: String) -> Result<(), String> {
    let store = store();
    let session = store.session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't rename it yet. {why}"));
    }
    store.rename(&id, &title)?;
    changed(&app);
    Ok(())
}

/// Ticks or unticks one of My actions, in its meeting file.
#[tauri::command]
pub fn set_action_done(app: AppHandle, id: String, line: String, done: bool) -> Result<(), String> {
    let store = store();
    let session = store.session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't change it yet. {why}"));
    }
    store.set_done(&id, &line, done)?;
    changed(&app);
    Ok(())
}

/// The note templates, from `notes templates`.
#[tauri::command]
pub fn list_templates() -> Result<Vec<String>, String> {
    let output = Command::new(sidecar()?)
        .arg("templates")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run notes templates: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
}

/// Writes the notes again with this template, through the job queue.
#[tauri::command]
pub fn regenerate_meeting(app: AppHandle, id: String, template: String) -> Result<(), String> {
    let session = store().session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't write them again yet. {why}"));
    }
    if !list_templates()?.contains(&template) {
        return Err(format!("There's no template called {template}."));
    }
    if std::fs::read_to_string(session.join("transcript.txt")).ok().is_none_or(|t| t.trim().is_empty()) {
        return Err("This meeting has no transcript to write notes from.".into());
    }
    jobs::enqueue(&app, Job::Regenerate(session, template));
    Ok(())
}

/// A meeting with audio but no transcript (transcription failed, say because the
/// models weren't downloaded): transcribe it and write the notes, as after a recording.
#[tauri::command]
pub fn transcribe_meeting(app: AppHandle, id: String) -> Result<(), String> {
    let session = store().session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't transcribe it yet. {why}"));
    }
    if !store::has_audio(&session) {
        return Err("This meeting's audio has been deleted, so it can't be transcribed.".into());
    }
    jobs::enqueue(&app, Job::Recorded(session));
    Ok(())
}

/// Copies the full notes prompt, ready to paste into claude.ai.
#[tauri::command]
pub fn copy_prompt(id: String) -> Result<(), String> {
    jobs::copy_for_claude(&store().session(&id)?)
}

/// Saves notes pasted back from claude.ai as the meeting file (`notes save`).
#[tauri::command]
pub fn save_pasted_notes(app: AppHandle, id: String, text: String) -> Result<(), String> {
    let session = store().session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't save them yet. {why}"));
    }
    if text.trim().is_empty() {
        return Err("Paste the notes first.".into());
    }
    let mut child = Command::new(sidecar()?)
        .arg("save")
        .arg(&session)
        .arg("--json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("can't run notes save: {e}"))?;
    child.stdin.take().expect("piped stdin").write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Saved {
        ok: bool,
        error: Option<String>,
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    let saved: Saved = serde_json::from_str(last).unwrap_or_default();
    if !saved.ok {
        return Err(saved.error.unwrap_or_else(|| format!("notes save exited with {}", output.status)));
    }
    app.state::<Jobs>().forget(&session);
    crate::refresh_tray(&app);
    changed(&app);
    Ok(())
}

/// Moves each meeting's session folder and meeting file to the Trash. Meetings
/// still recording or being written are skipped and named in the error.
#[tauri::command]
pub fn delete_meetings(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    let store = store();
    let files = store.meeting_files();
    let mut skipped = Vec::new();
    for id in &ids {
        let result = store.session(id).and_then(|session| {
            if let Some(why) = busy(&app, &session) {
                return Err(why.to_string());
            }
            if let Some(file) = files.get(id) {
                trash(file)?;
            }
            trash(&session)?;
            app.state::<Jobs>().forget(&session);
            Ok(())
        });
        if let Err(why) = result {
            skipped.push(why);
        }
    }
    crate::refresh_tray(&app);
    changed(&app);
    match skipped.len() {
        0 => Ok(()),
        1 if ids.len() == 1 => Err(format!("Couldn't delete it. {}", skipped[0])),
        n => Err(format!("{n} of {} couldn't be deleted. {}", ids.len(), skipped[0])),
    }
}

/// NSFileManager's trashItemAtURL: no Finder sound, and Put Back works.
#[cfg(target_os = "macos")]
fn trash(path: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| format!("Can't move {} to the Trash: {}", path.display(), e.localizedDescription()))
}

#[cfg(not(target_os = "macos"))]
fn trash(path: &Path) -> Result<(), String> {
    Err(format!("Can't move {} to the Trash on this system.", path.display()))
}
