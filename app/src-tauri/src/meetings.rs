//! The notes window: past meetings and what each one has (notes, transcript,
//! bullets), plus the actions on a meeting.
//!
//! A meeting is a session folder. Its notes are the meeting file in the notes
//! folder, found through the session's `meeting-file.txt` or the `session:` line
//! in a file's header, so a file renamed in Finder is still found. The files stay
//! the source of truth: nothing here is cached.
//!
//! The page knows a meeting only by its session folder's name (its id), never a path.
//! Step 7 moves the reading side into `crates/store`, next to the search index.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::jobs::{self, Job, Jobs, Problem, Stage};
use crate::recorder::{sidecar, Recorder};

const LABEL: &str = "notes";

/// The meeting to show once the window's page asks for it (a new window isn't listening yet).
#[derive(Default)]
pub struct Requested(Mutex<Option<String>>);

/// The CLI's notes folder: MINUTELY_NOTES_DIR, else ~/Documents/Meeting Notes.
pub fn notes_dir(app: &AppHandle) -> PathBuf {
    match std::env::var_os("MINUTELY_NOTES_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().document_dir().unwrap_or_default().join("Meeting Notes"),
    }
}

/// `~/Library/Application Support/Minutely/sessions`, where the CLI records.
pub fn sessions_dir(app: &AppHandle) -> PathBuf {
    app.path().data_dir().unwrap_or_default().join("Minutely").join("sessions")
}

/// Opens the notes window, on a meeting if one is given.
pub fn open(app: &AppHandle, session: Option<&Path>) {
    let id = session.and_then(|s| s.file_name()).map(|n| n.to_string_lossy().into_owned());
    if let Some(id) = &id {
        *app.state::<Requested>().0.lock().unwrap() = Some(id.clone());
    }
    if let Err(e) = crate::show_window(app, LABEL, "Minutely Notes", (980.0, 660.0)) {
        eprintln!("minutely: can't open the notes window: {e}");
        return;
    }
    if let Some(id) = id {
        let _ = app.emit_to(LABEL, "select-meeting", id);
    }
}

/// An old "notes:<file>" notification: open the window on the file's meeting, or the file itself.
pub fn open_file_or_window(app: &AppHandle, file: &Path) {
    match read_header(file).and_then(|h| h.session) {
        Some(session) => open(app, Some(Path::new(&session))),
        None => {
            if let Err(e) = app.opener().open_path(file.to_string_lossy(), None::<&str>) {
                eprintln!("minutely: can't open {}: {e}", file.display());
            }
        }
    }
}

/// Something about the meetings changed: tell the notes window to reload. Any thread.
pub fn changed(app: &AppHandle) {
    let _ = app.emit_to(LABEL, "meetings-changed", ());
}

// MARK: reading

/// One row of the list.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    /// The session folder's name, e.g. 2026-12-14_173105.
    id: String,
    /// ISO 8601: from meta.json when there is one, else the folder name (local time).
    started_at: String,
    stopped_at: Option<String>,
    /// The notes' `# ` heading, else the meeting file's name.
    title: Option<String>,
    status: Status,
}

#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Recording,
    Queued,
    Transcribing,
    Writing,
    Ready,
    /// A transcript but no notes (they failed, or were never written).
    NoNotes,
    /// The transcript is empty: nothing was heard.
    Empty,
    /// No transcript: transcription failed, or never ran.
    NoTranscript,
}

/// Everything the viewer shows for one meeting.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    #[serde(flatten)]
    meeting: Meeting,
    /// The meeting file's notes, without its header and the transcript appended to it.
    notes: Option<String>,
    file_name: Option<String>,
    template: Option<String>,
    model: Option<String>,
    transcript: Option<String>,
    bullets: Option<String>,
    /// The last job's failure, if the notes haven't been written since.
    problem: Option<Problem>,
}

#[derive(Default)]
struct Header {
    session: Option<String>,
    template: Option<String>,
    model: Option<String>,
}

/// The YAML header of a meeting file. Only the first few lines are read.
fn read_header(file: &Path) -> Option<Header> {
    use std::io::{BufRead, BufReader};
    let reader = BufReader::new(std::fs::File::open(file).ok()?);
    let mut lines = reader.lines().map_while(Result::ok);
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut header = Header::default();
    for line in lines.take(20) {
        if line.trim() == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches('"').to_string();
        match key.trim() {
            "session" => header.session = Some(value),
            "template" => header.template = Some(value),
            "model" => header.model = Some(value),
            _ => {}
        }
    }
    Some(header)
}

/// Session id → meeting file. The session's `meeting-file.txt` wins; otherwise
/// the notes folder's headers say which session each file belongs to.
fn meeting_files(app: &AppHandle) -> HashMap<String, PathBuf> {
    let mut files = HashMap::new();
    for path in std::fs::read_dir(notes_dir(app)).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())) {
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        if let Some(session) = read_header(&path).and_then(|h| h.session) {
            if let Some(id) = Path::new(&session).file_name() {
                files.insert(id.to_string_lossy().into_owned(), path);
            }
        }
    }
    for entry in std::fs::read_dir(sessions_dir(app)).into_iter().flatten().filter_map(|e| e.ok()) {
        let pointer = entry.path().join("meeting-file.txt");
        if let Ok(file) = std::fs::read_to_string(&pointer) {
            let file = PathBuf::from(file.trim());
            if file.is_file() {
                files.insert(entry.file_name().to_string_lossy().into_owned(), file);
            }
        }
    }
    files
}

/// The session folder for an id from the page, if it is one.
fn session_path(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    let valid = !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\']);
    let path = sessions_dir(app).join(id);
    if valid && path.is_dir() { Ok(path) } else { Err(format!("no meeting {id}")) }
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// "2026-12-14_163855" → "2026-12-14T16:38:55", which the page reads as local time.
fn folder_time(id: &str) -> String {
    let b = id.as_bytes();
    if b.len() == 17 && b[10] == b'_' {
        format!("{}T{}:{}:{}", &id[..10], &id[11..13], &id[13..15], &id[15..17])
    } else {
        id.to_string()
    }
}

/// The notes part of a meeting file: after the header, before the appended transcript.
fn notes_of(content: &str) -> String {
    let mut body = content;
    if let Some(rest) = content.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n") {
            body = &rest[end + 5..];
        }
    }
    if let Some(cut) = body.rfind("\n---\n\n## Transcript\n") {
        body = &body[..cut];
    }
    body.trim().to_string()
}

fn title_of(notes: &str) -> Option<String> {
    notes.lines().find_map(|l| l.strip_prefix("# ")).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn meeting(app: &AppHandle, id: &str, session: &Path, file: Option<&Path>) -> Meeting {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Meta {
        started_at: Option<String>,
        stopped_at: Option<String>,
    }
    let meta: Option<Meta> = read(&session.join("meta.json")).and_then(|s| serde_json::from_str(&s).ok());
    let recording = app.state::<Recorder>().session_clock().is_some_and(|(s, _)| s == session);
    let transcript = read(&session.join("transcript.txt"));
    let status = if recording {
        Status::Recording
    } else if let Some(stage) = app.state::<Jobs>().stage(session) {
        match stage {
            Stage::Queued => Status::Queued,
            Stage::Transcribing => Status::Transcribing,
            Stage::Writing => Status::Writing,
        }
    } else if file.is_some() {
        Status::Ready
    } else {
        match &transcript {
            Some(t) if t.trim().is_empty() => Status::Empty,
            Some(_) => Status::NoNotes,
            None => Status::NoTranscript,
        }
    };
    let title = file.map(|f| {
        read(f).as_deref().map(notes_of).as_deref().and_then(title_of).unwrap_or_else(|| {
            // "2026-12-14 1656 Standup" → "Standup"
            let stem = f.file_stem().unwrap_or_default().to_string_lossy();
            stem.splitn(3, ' ').nth(2).unwrap_or(&stem).to_string()
        })
    });
    let (started_at, stopped_at) = match meta {
        Some(m) => (m.started_at.unwrap_or_else(|| folder_time(id)), m.stopped_at),
        None => (folder_time(id), None),
    };
    Meeting { id: id.to_string(), started_at, stopped_at, title, status }
}

/// Every session, newest first.
#[tauri::command]
pub fn list_meetings(app: AppHandle) -> Vec<Meeting> {
    let files = meeting_files(&app);
    let mut ids: Vec<String> = std::fs::read_dir(sessions_dir(&app))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|id| !id.starts_with('.'))
        .collect();
    ids.sort();
    ids.reverse();
    let sessions = sessions_dir(&app);
    ids.iter().map(|id| meeting(&app, id, &sessions.join(id), files.get(id).map(PathBuf::as_path))).collect()
}

#[tauri::command]
pub fn get_meeting(app: AppHandle, id: String) -> Result<MeetingDetail, String> {
    let session = session_path(&app, &id)?;
    let file = meeting_files(&app).remove(&id);
    let header = file.as_deref().and_then(read_header).unwrap_or_default();
    let jobs = app.state::<Jobs>();
    let problem = jobs.problem(&session);
    if jobs.mark_seen(&session) {
        crate::refresh_tray(&app);
    }
    Ok(MeetingDetail {
        meeting: meeting(&app, &id, &session, file.as_deref()),
        notes: file.as_deref().and_then(read).map(|c| notes_of(&c)),
        file_name: file.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()),
        template: header.template,
        model: header.model,
        transcript: read(&session.join("transcript.txt")),
        bullets: read(&session.join("bullets.md")).filter(|b| !b.trim().is_empty()),
        problem,
    })
}

/// The meeting asked for by a notification or the menu, once.
#[tauri::command]
pub fn requested_meeting(app: AppHandle) -> Option<String> {
    app.state::<Requested>().0.lock().unwrap().take()
}

// MARK: actions

/// Whether the meeting is being recorded or has a job queued or running.
fn busy(app: &AppHandle, session: &Path) -> Option<&'static str> {
    if app.state::<Recorder>().session_clock().is_some_and(|(s, _)| s == session) {
        Some("It's still recording.")
    } else if app.state::<Jobs>().stage(session).is_some() {
        Some("Its notes are being written.")
    } else {
        None
    }
}

fn file_of(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    meeting_files(app).remove(id).ok_or_else(|| "This meeting has no notes file.".to_string())
}

#[tauri::command]
pub fn open_in_editor(app: AppHandle, id: String) -> Result<(), String> {
    session_path(&app, &id)?;
    let file = file_of(&app, &id)?;
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Same rules as the CLI's `safeFileName`.
fn safe_file_name(title: &str) -> String {
    let cleaned: String =
        title.chars().map(|c| if "/\\:*?\"<>|#`".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(80).collect::<String>().trim().to_string()
}

/// The meeting file with its first `# ` line after the header set to the title,
/// or one added if there's none.
fn retitle(content: &str, title: &str) -> String {
    let body_start = content
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n").map(|end| 4 + end + 5))
        .unwrap_or(0);
    let (head, body) = content.split_at(body_start);
    let mut done = false;
    let mut lines: Vec<String> = body
        .split('\n')
        .map(|line| {
            if !done && line.starts_with("# ") {
                done = true;
                format!("# {title}")
            } else {
                line.to_string()
            }
        })
        .collect();
    if !done {
        let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
        lines.splice(first..first, [format!("# {title}"), String::new()]);
    }
    format!("{head}{}", lines.join("\n"))
}

/// Sets the notes' `# ` title and renames the file to match.
#[tauri::command]
pub fn rename_meeting(app: AppHandle, id: String, title: String) -> Result<(), String> {
    let session = session_path(&app, &id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't rename it yet. {why}"));
    }
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = safe_file_name(&title);
    if safe.is_empty() {
        return Err("The title needs some letters or numbers.".into());
    }
    let file = file_of(&app, &id)?;
    let content = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;

    let updated = retitle(&content, &title);

    // "2026-12-14 1656 Old title.md" keeps its date and time.
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let parts: Vec<&str> = stem.splitn(3, ' ').collect();
    let stamp = match parts[..] {
        [date, time, ..] if date.len() == 10 && time.len() == 4 && time.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{date} {time}")
        }
        _ => {
            let t = folder_time(&id).replace('T', " ").replace(':', "");
            t.get(..15).unwrap_or(&t).to_string()
        }
    };
    let target = file.with_file_name(format!("{stamp} {safe}.md"));
    let same_file = target.to_string_lossy().to_lowercase() == file.to_string_lossy().to_lowercase();
    if target.exists() && !same_file {
        return Err(format!("There's already a meeting file called {}.", target.file_name().unwrap().to_string_lossy()));
    }
    let tmp = file.with_file_name(format!(".{stamp} {safe}.md.tmp"));
    std::fs::write(&tmp, updated).map_err(|e| e.to_string())?;
    if !same_file {
        std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
    } else {
        // Only the case changed (or nothing): replace in place.
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    }
    std::fs::write(session.join("meeting-file.txt"), target.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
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
    let session = session_path(&app, &id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't write them again yet. {why}"));
    }
    if !list_templates()?.contains(&template) {
        return Err(format!("There's no template called {template}."));
    }
    if read(&session.join("transcript.txt")).is_none_or(|t| t.trim().is_empty()) {
        return Err("This meeting has no transcript to write notes from.".into());
    }
    jobs::enqueue(&app, Job::Regenerate(session, template));
    Ok(())
}

/// Copies the full notes prompt, ready to paste into claude.ai.
#[tauri::command]
pub fn copy_prompt(app: AppHandle, id: String) -> Result<(), String> {
    jobs::copy_for_claude(&session_path(&app, &id)?)
}

/// Saves notes pasted back from claude.ai as the meeting file (`notes save`).
#[tauri::command]
pub fn save_pasted_notes(app: AppHandle, id: String, text: String) -> Result<(), String> {
    let session = session_path(&app, &id)?;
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
    let files = meeting_files(&app);
    let mut skipped = Vec::new();
    for id in &ids {
        let result = session_path(&app, id).and_then(|session| {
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

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "---\ndate: 2026-12-10T09:30:00+11:00\nsession: \"/x/2026-12-10_093000\"\ntemplate: default\nmodel: m\n---\n\n# Old title\n\n## Topic\n\n- a point\n\n---\n\n## Transcript\n\n[00:00:01] Me: hello  \n";

    #[test]
    fn notes_drop_header_and_transcript() {
        assert_eq!(notes_of(FILE), "# Old title\n\n## Topic\n\n- a point");
        assert_eq!(notes_of("# Just notes\n\n- x\n"), "# Just notes\n\n- x");
        assert_eq!(title_of(&notes_of(FILE)).as_deref(), Some("Old title"));
    }

    #[test]
    fn retitle_keeps_everything_else() {
        let out = retitle(FILE, "New: title");
        assert_eq!(out, FILE.replace("# Old title", "# New: title"));
        let none = "---\na: b\n---\n\n## Topic\n";
        assert_eq!(retitle(none, "T"), "---\na: b\n---\n\n# T\n\n## Topic\n");
    }

    #[test]
    fn file_names_match_the_cli() {
        assert_eq!(safe_file_name("  Q3: plan / review #2 "), "Q3 plan review 2");
        assert_eq!(safe_file_name("::"), "");
        assert_eq!(folder_time("2026-12-14_163855"), "2026-12-14T16:38:55");
    }
}
