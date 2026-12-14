//! The job queue: after a recording stops, `notes transcribe --json` and then
//! `notes summarise --json` run on it. Sessions are processed one at a time, in
//! the order they were recorded, while new recordings can start.
//!
//! The outcome is a notification. A failure also leaves a "problem" behind: the
//! tray shows a warning and a menu item until the problem is looked at.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread;

use serde::Deserialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

use crate::notify;
use crate::recorder::sidecar;

pub struct Jobs {
    queue: Mutex<Sender<PathBuf>>,
    /// Sessions queued or being processed.
    pending: AtomicUsize,
    /// Failures not looked at yet, oldest first.
    problems: Mutex<Vec<Problem>>,
}

#[derive(Clone)]
struct Problem {
    session: PathBuf,
    title: String,
    message: String,
    /// The transcript is there, so `notes prompt` + claude.ai can write the notes.
    copy_for_claude: bool,
}

/// The result line of `transcribe --json` and `summarise --json`.
#[derive(Deserialize, Debug, Default)]
#[serde(default)]
struct JobResult {
    ok: bool,
    error: Option<String>,
    /// transcribe: nothing was heard.
    empty: bool,
    /// summarise: the meeting file and its title.
    file: Option<PathBuf>,
    title: Option<String>,
    /// summarise: whether pasting the prompt into claude.ai would help.
    fallback_helps: bool,
}

enum Outcome {
    Notes { file: PathBuf, title: String },
    Empty,
    Failed(Problem),
}

impl Jobs {
    /// Starts the worker thread.
    pub fn new(app: &AppHandle) -> Jobs {
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let app = app.clone();
        thread::spawn(move || {
            for session in rx {
                let outcome = process(&session);
                let jobs = app.state::<Jobs>();
                if let Outcome::Failed(problem) = &outcome {
                    jobs.problems.lock().unwrap().push(problem.clone());
                }
                jobs.pending.fetch_sub(1, Ordering::SeqCst);
                crate::refresh_tray(&app);
                report(&app, outcome);
            }
        });
        Jobs { queue: Mutex::new(tx), pending: AtomicUsize::new(0), problems: Mutex::new(Vec::new()) }
    }

    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    pub fn has_problems(&self) -> bool {
        !self.problems.lock().unwrap().is_empty()
    }
}

/// Queues a stopped recording for transcription and notes.
pub fn enqueue(app: &AppHandle, session: PathBuf) {
    let jobs = app.state::<Jobs>();
    jobs.pending.fetch_add(1, Ordering::SeqCst);
    eprintln!("minutely: queued {} ({} pending)", session.display(), jobs.pending());
    if jobs.queue.lock().unwrap().send(session).is_err() {
        // Only if the worker thread panicked.
        jobs.pending.fetch_sub(1, Ordering::SeqCst);
        crate::recorder::show_error(app, "Notes failed", "The notes queue has stopped. Restart Minutely.");
    }
    crate::refresh_tray(app);
}

fn process(session: &Path) -> Outcome {
    let failed = |title: &str, message: String, copy_for_claude| {
        Outcome::Failed(Problem { session: session.to_path_buf(), title: title.into(), message, copy_for_claude })
    };
    let transcript = match run("transcribe", session) {
        Ok(r) if r.ok => r,
        Ok(r) => return failed("Transcription failed", r.error.unwrap_or_default(), false),
        Err(e) => return failed("Transcription failed", e, false),
    };
    if transcript.empty {
        return Outcome::Empty;
    }
    match run("summarise", session) {
        Ok(JobResult { ok: true, file: Some(file), title, .. }) => {
            let title = title.unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            Outcome::Notes { file, title }
        }
        Ok(r) if r.ok => failed("Notes failed, transcript saved", "summarise reported success but no file".into(), true),
        Ok(r) => failed("Notes failed, transcript saved", r.error.unwrap_or_default(), r.fallback_helps),
        Err(e) => failed("Notes failed, transcript saved", e, true),
    }
}

/// Runs `notes <command> <session> --json` and reads its last stdout line.
fn run(command: &str, session: &Path) -> Result<JobResult, String> {
    eprintln!("minutely: {command} {}", session.display());
    let output = Command::new(sidecar()?)
        .arg(command)
        .arg(session)
        .arg("--json")
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("can't run notes {command}: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    serde_json::from_str(last).map_err(|_| format!("notes {command} exited with {} and no result line", output.status))
}

/// Notification ids: `notes:<file>`, `problem:<session>`, `empty:<session>`.
fn report(app: &AppHandle, outcome: Outcome) {
    match outcome {
        Outcome::Notes { file, title } => {
            eprintln!("minutely: notes written to {}", file.display());
            crate::recent::refresh(app);
            if !notify::post(&format!("notes:{}", file.display()), &format!("Notes ready: {title}"), "Click to open them.") {
                open(app, &file);
            }
        }
        Outcome::Empty => {
            let body = "The recording has no speech, so no notes were written.";
            if !notify::post("empty:", "Nothing was heard", body) {
                crate::recorder::show_info(app, "Nothing was heard", body);
            }
        }
        Outcome::Failed(problem) => {
            let body = first_line(&problem.message);
            if !notify::post(&format!("problem:{}", problem.session.display()), &problem.title, &body) {
                show_problem(app, Some(&problem.session));
            }
        }
    }
}

/// A notification was clicked.
pub fn clicked(app: &AppHandle, id: &str) {
    if let Some(file) = id.strip_prefix("notes:") {
        // Step 6 opens the viewer on this meeting instead.
        open(app, Path::new(file));
    } else if let Some(session) = id.strip_prefix("problem:") {
        show_problem(app, Some(Path::new(session)));
    } else if id.starts_with("silence:") {
        crate::recorder::explain_silence(app);
    }
}

fn open(app: &AppHandle, file: &Path) {
    if let Err(e) = app.opener().open_path(file.to_string_lossy(), None::<&str>) {
        eprintln!("minutely: can't open {}: {e}", file.display());
    }
}

/// Shows a failure in full, with Copy for Claude when that helps. Seeing it
/// clears it. With no session given, shows the oldest one.
pub fn show_problem(app: &AppHandle, session: Option<&Path>) {
    let jobs = app.state::<Jobs>();
    let problem = {
        let mut problems = jobs.problems.lock().unwrap();
        let index = match session {
            Some(s) => problems.iter().position(|p| p.session == s),
            None => (!problems.is_empty()).then_some(0),
        };
        match index {
            Some(i) => problems.remove(i),
            None => return, // already looked at
        }
    };
    crate::refresh_tray(app);

    let mut message = format!("{}\n\nSession: {}", problem.message, problem.session.display());
    if problem.copy_for_claude {
        message += "\n\nThe transcript is saved. Copy for Claude copies the full prompt, ready to paste into claude.ai.";
    }
    #[cfg(target_os = "macos")]
    let _ = app.show();
    let dialog = app.dialog().message(message).title(&problem.title).kind(MessageDialogKind::Error);
    if !problem.copy_for_claude {
        dialog.show(|_| {});
        return;
    }
    let app = app.clone();
    dialog
        .buttons(MessageDialogButtons::OkCancelCustom("Copy for Claude".into(), "Close".into()))
        .show(move |copy| {
            if copy {
                if let Err(e) = copy_for_claude(&problem.session) {
                    crate::recorder::show_error(&app, "Couldn't copy the prompt", &e);
                }
            }
        });
}

/// `notes prompt <session> | pbcopy`
fn copy_for_claude(session: &Path) -> Result<(), String> {
    let prompt = Command::new(sidecar()?)
        .arg("prompt")
        .arg(session)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("can't run notes prompt: {e}"))?;
    if !prompt.status.success() || prompt.stdout.is_empty() {
        return Err(format!("notes prompt exited with {}", prompt.status));
    }
    let mut pbcopy = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't run pbcopy: {e}"))?;
    use std::io::Write;
    pbcopy.stdin.take().expect("piped stdin").write_all(&prompt.stdout).map_err(|e| e.to_string())?;
    pbcopy.wait().map_err(|e| e.to_string())?;
    Ok(())
}

fn first_line(message: &str) -> String {
    message.lines().find(|l| !l.trim().is_empty()).unwrap_or("Unknown error").to_string()
}
