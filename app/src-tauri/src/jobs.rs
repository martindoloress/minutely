//! The job queue: after a recording stops, `notes transcribe --json` and then
//! `notes summarise --json` run on it. Sessions are processed one at a time, in
//! the order they were recorded, while new recordings can start.
//!
//! The outcome is a notification. A failure also leaves a "problem" behind: the
//! tray shows a warning and a menu item until the problem is looked at in the
//! notes window.
//!
//! Regenerating a meeting's notes with another template also goes through the
//! queue, as a summarise-only job.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::notify;
use crate::recorder::sidecar;

pub struct Jobs {
    queue: Mutex<Sender<Job>>,
    /// Sessions queued or being processed.
    pending: AtomicUsize,
    /// Where each of those sessions is, for the notes list.
    stages: Mutex<HashMap<PathBuf, Stage>>,
    /// Failures, oldest first. The tray warns until each has been seen.
    problems: Mutex<Vec<Problem>>,
}

pub enum Job {
    /// A recording that just stopped: transcribe, then write notes with the default template.
    Recorded(PathBuf),
    /// Write the notes again with this template.
    Regenerate(PathBuf, String),
}

impl Job {
    fn session(&self) -> &Path {
        match self {
            Job::Recorded(s) | Job::Regenerate(s, _) => s,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Queued,
    Transcribing,
    TellingVoices,
    Writing,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    #[serde(skip)]
    session: PathBuf,
    title: String,
    message: String,
    /// The transcript is there, so `notes prompt` + claude.ai can write the notes.
    copy_for_claude: bool,
    #[serde(skip)]
    seen: bool,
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
    /// summarise: voices still without a name, worth asking about.
    unnamed: usize,
    /// summarise: voices whose name is a guess.
    guessed: usize,
}

/// A line before the result: what the command has got to.
#[derive(Deserialize)]
struct Progress {
    stage: String,
}

enum Outcome {
    /// `unnamed`: voices to ask who they are, `guessed`: names to check. Only after a new recording.
    Notes { title: String, unnamed: usize, guessed: usize },
    Empty,
    Failed(Problem),
}

impl Jobs {
    /// Starts the worker thread.
    pub fn new(app: &AppHandle) -> Jobs {
        let (tx, rx) = mpsc::channel::<Job>();
        let app = app.clone();
        thread::spawn(move || {
            for job in rx {
                let session = job.session().to_path_buf();
                let outcome = process(&app, &job);
                let jobs = app.state::<Jobs>();
                {
                    let mut problems = jobs.problems.lock().unwrap();
                    // A newer outcome replaces an older failure of the same meeting.
                    problems.retain(|p| p.session != session);
                    if let Outcome::Failed(problem) = &outcome {
                        problems.push(problem.clone());
                    }
                }
                jobs.stages.lock().unwrap().remove(&session);
                jobs.pending.fetch_sub(1, Ordering::SeqCst);
                crate::refresh_tray(&app);
                crate::meetings::changed(&app);
                report(&app, &session, outcome);
            }
        });
        Jobs {
            queue: Mutex::new(tx),
            pending: AtomicUsize::new(0),
            stages: Mutex::new(HashMap::new()),
            problems: Mutex::new(Vec::new()),
        }
    }

    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    /// Whether there's a failure nobody has looked at yet.
    pub fn has_problems(&self) -> bool {
        self.problems.lock().unwrap().iter().any(|p| !p.seen)
    }

    pub fn stage(&self, session: &Path) -> Option<Stage> {
        self.stages.lock().unwrap().get(session).copied()
    }

    /// The session's last failure, if its notes haven't been written since.
    pub fn problem(&self, session: &Path) -> Option<Problem> {
        self.problems.lock().unwrap().iter().find(|p| p.session == session).cloned()
    }

    /// The oldest failure not looked at yet.
    pub fn first_unseen(&self) -> Option<PathBuf> {
        self.problems.lock().unwrap().iter().find(|p| !p.seen).map(|p| p.session.clone())
    }

    /// The notes window showed this session's failure. Returns whether that changed anything.
    pub fn mark_seen(&self, session: &Path) -> bool {
        let mut changed = false;
        for p in self.problems.lock().unwrap().iter_mut().filter(|p| p.session == session && !p.seen) {
            p.seen = true;
            changed = true;
        }
        changed
    }

    /// The meeting was deleted.
    pub fn forget(&self, session: &Path) {
        self.problems.lock().unwrap().retain(|p| p.session != session);
    }

    fn set_stage(&self, session: &Path, stage: Stage) {
        self.stages.lock().unwrap().insert(session.to_path_buf(), stage);
    }
}

/// Queues a job: a stopped recording, or notes to write again.
pub fn enqueue(app: &AppHandle, job: Job) {
    let jobs = app.state::<Jobs>();
    let session = job.session().to_path_buf();
    jobs.pending.fetch_add(1, Ordering::SeqCst);
    jobs.set_stage(&session, Stage::Queued);
    eprintln!("minutely: queued {} ({} pending)", session.display(), jobs.pending());
    if jobs.queue.lock().unwrap().send(job).is_err() {
        // Only if the worker thread panicked.
        jobs.pending.fetch_sub(1, Ordering::SeqCst);
        jobs.stages.lock().unwrap().remove(&session);
        crate::recorder::show_error(app, "Notes failed", "The notes queue has stopped. Restart Minutely.");
    }
    crate::refresh_tray(app);
    crate::meetings::changed(app);
}

/// Queues every finished meeting (meta.json has `stoppedAt`, so not one `notes
/// start` is still recording) that has audio but no transcript, and isn't
/// recording in the app or already queued. Run when the models have just been downloaded, so meetings
/// recorded without them get their notes.
pub fn retry_untranscribed(app: &AppHandle) {
    let store = crate::meetings::store();
    for id in store.ids() {
        let Ok(session) = store.session(&id) else { continue };
        if session.join("transcript.txt").exists() || !store::has_audio(&session) {
            continue;
        }
        let stopped = std::fs::read_to_string(session.join("meta.json")).ok().and_then(|m| {
            serde_json::from_str::<serde_json::Value>(&m).ok().map(|v| v.get("stoppedAt").is_some_and(|t| !t.is_null()))
        });
        if stopped != Some(true) {
            continue;
        }
        if crate::meetings::busy(app, &session).is_none() {
            enqueue(app, Job::Recorded(session));
        }
    }
}

fn process(app: &AppHandle, job: &Job) -> Outcome {
    let session = job.session();
    let failed = |title: &str, message: String, copy_for_claude| {
        Outcome::Failed(Problem { session: session.to_path_buf(), title: title.into(), message, copy_for_claude, seen: false })
    };
    let stage = |stage| {
        app.state::<Jobs>().set_stage(session, stage);
        crate::meetings::changed(app);
    };
    let template = match job {
        Job::Recorded(_) => {
            stage(Stage::Transcribing);
            let transcript = match run("transcribe", session, &[], |s| {
                if s == "voices" {
                    stage(Stage::TellingVoices);
                }
            }) {
                Ok(r) if r.ok => r,
                Ok(r) => return failed("Transcription failed", r.error.unwrap_or_default(), false),
                Err(e) => return failed("Transcription failed", e, false),
            };
            if transcript.empty {
                return Outcome::Empty;
            }
            None
        }
        Job::Regenerate(_, template) => Some(template.as_str()),
    };
    stage(Stage::Writing);
    let args: Vec<&str> = template.map(|t| vec!["--template", t]).unwrap_or_default();
    match run("summarise", session, &args, |_| {}) {
        Ok(JobResult { ok: true, file: Some(file), title, unnamed, guessed, .. }) => {
            let title = title.unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            let (unnamed, guessed) = if matches!(job, Job::Recorded(_)) { (unnamed, guessed) } else { (0, 0) };
            Outcome::Notes { title, unnamed, guessed }
        }
        Ok(r) if r.ok => failed("Notes failed, transcript saved", "summarise reported success but no file".into(), true),
        Ok(r) => failed("Notes failed, transcript saved", r.error.unwrap_or_default(), r.fallback_helps),
        Err(e) => failed("Notes failed, transcript saved", e, true),
    }
}

/// Runs `notes <command> <session> [args] --json` and reads its last stdout line.
/// `progress` gets the stages it reports on the way.
fn run(command: &str, session: &Path, args: &[&str], progress: impl Fn(&str)) -> Result<JobResult, String> {
    eprintln!("minutely: {command} {} {}", session.display(), args.join(" "));
    let mut child = Command::new(sidecar()?)
        .arg(command)
        .arg(session)
        .args(args)
        .arg("--json")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("can't run notes {command}: {e}"))?;
    let last = follow(BufReader::new(child.stdout.take().expect("piped stdout")), progress);
    let status = child.wait().map_err(|e| format!("can't run notes {command}: {e}"))?;
    serde_json::from_str(&last).map_err(|_| format!("notes {command} exited with {status} and no result line"))
}

/// Reads a command's output to the end, passing on its stages. Returns the last line.
fn follow(mut output: impl BufRead, progress: impl Fn(&str)) -> String {
    let mut last = String::new();
    let mut line = Vec::new();
    while output.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line).trim().to_string();
        line.clear();
        if let Ok(p) = serde_json::from_str::<Progress>(&text) {
            progress(&p.stage);
        } else if !text.is_empty() {
            last = text;
        }
    }
    last
}

/// What the notification asks about the voices, if anything.
fn whos_who(unnamed: usize, guessed: usize) -> Option<String> {
    let voices = |n| if n == 1 { "1 voice".to_string() } else { format!("{n} voices") };
    match (unnamed, guessed) {
        (0, 0) => None,
        (n, 0) => Some(format!("{} unnamed. Who's who?", voices(n))),
        (0, 1) => Some("1 name is a guess. Is it right?".into()),
        (0, g) => Some(format!("{g} names are guesses. Are they right?")),
        (n, g) => Some(format!("{} unnamed, {g} guessed. Who's who?", voices(n))),
    }
}

/// Notification ids: `meeting:<session>` (notes ready), `voices:<session>` (the same, with
/// voices to name or check), `problem:<session>`, `empty:`.
fn report(app: &AppHandle, session: &Path, outcome: Outcome) {
    match outcome {
        Outcome::Notes { title, unnamed, guessed } => {
            // The file name is the meeting's title: keep it out of the log.
            eprintln!("minutely: notes written for {}", session.display());
            let (id, body) = match whos_who(unnamed, guessed) {
                Some(ask) => ("voices", ask),
                None => ("meeting", "Click to open them.".to_string()),
            };
            if !notify::post(&format!("{id}:{}", session.display()), &format!("Notes ready: {title}"), &body) {
                crate::meetings::open(app, Some(session));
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
                crate::meetings::open(app, Some(session));
            }
        }
    }
}

/// A notification was clicked.
pub fn clicked(app: &AppHandle, id: &str) {
    if let Some(session) = id.strip_prefix("meeting:").or_else(|| id.strip_prefix("problem:")) {
        crate::meetings::open(app, Some(Path::new(session)));
    } else if let Some(session) = id.strip_prefix("voices:") {
        crate::meetings::open_tab(app, Path::new(session), "voices");
    } else if let Some(file) = id.strip_prefix("notes:") {
        // From before the notes window: the id is the meeting file.
        crate::meetings::open_file_or_window(app, Path::new(file));
    } else if id.starts_with("silence:") {
        crate::recorder::explain_silence(app);
    } else if id.starts_with("mic:") {
        crate::recorder::explain_mic(app);
    } else if id.starts_with("speed:") {
        crate::recorder::explain_speed(app);
    } else if id.starts_with("models:") {
        let _ = crate::settings::open_setup_tab(app);
    } else if id.starts_with("call:") || id.starts_with("recording:") {
        crate::calls::clicked(app, id);
    }
}

/// "⚠️ Notes failed…" in the menu: the oldest failure nobody has looked at.
pub fn show_problem(app: &AppHandle) {
    let session = app.state::<Jobs>().first_unseen();
    crate::meetings::open(app, session.as_deref());
}

/// `notes prompt <session> | pbcopy`
pub fn copy_for_claude(session: &Path) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn follows_the_stages_to_the_result() {
        let stages = RefCell::new(Vec::new());
        let output = "{\"stage\":\"voices\"}\nnoise\n{\"ok\":true,\"empty\":false,\"unnamed\":2}\n\n";
        let last = follow(output.as_bytes(), |s| stages.borrow_mut().push(s.to_string()));
        assert_eq!(*stages.borrow(), ["voices"]);
        let result: JobResult = serde_json::from_str(&last).unwrap();
        assert!(result.ok && result.unnamed == 2);
        assert_eq!(follow("".as_bytes(), |_| {}), "");
    }

    #[test]
    fn asks_about_the_voices() {
        assert_eq!(whos_who(0, 0), None);
        assert_eq!(whos_who(1, 0).unwrap(), "1 voice unnamed. Who's who?");
        assert_eq!(whos_who(0, 3).unwrap(), "3 names are guesses. Are they right?");
        assert_eq!(whos_who(2, 1).unwrap(), "2 voices unnamed, 1 guessed. Who's who?");
    }
}
