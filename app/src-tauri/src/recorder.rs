//! The `notes` sidecar: recording with `notes record --events`, then
//! `notes transcribe --json` and `notes summarise --json` after Stop.
//!
//! The recorder is never killed. It stops when it reads `stop` on stdin or when
//! stdin closes, so even if this app crashes the WAV files are finished properly.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

/// What the tray shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    /// Started, waiting for the recorder's `started` event (permission prompts can take a while).
    Starting,
    Recording,
    /// Stop was sent; the recorder is finishing its files.
    Stopping,
}

#[derive(Default)]
pub struct Recorder {
    running: Mutex<Option<Running>>,
    /// Sessions being transcribed and summarised.
    jobs: AtomicUsize,
}

struct Running {
    /// Taken (and so closed) when Stop is sent.
    stdin: Option<ChildStdin>,
    /// Set by the `started` event.
    session: Option<PathBuf>,
    /// Quit was chosen: don't transcribe after the recorder stops.
    quitting: bool,
}

/// One line of `notes record --events` output. Unknown fields are ignored.
#[derive(Deserialize, Debug)]
#[serde(tag = "event", rename_all = "kebab-case")]
enum Event {
    Started { session: PathBuf },
    Silence { track: String, seconds: u64 },
    AudioBack { track: String },
    Stopped { session: PathBuf, me_seconds: f64, others_seconds: f64 },
    Error { message: String },
}

/// The result line of `transcribe --json` and `summarise --json`.
#[derive(Deserialize, Debug, Default)]
#[serde(default)]
struct JobResult {
    ok: bool,
    error: Option<String>,
    /// transcribe: nothing was heard.
    empty: bool,
    /// summarise: the meeting file.
    file: Option<PathBuf>,
    /// summarise: whether pasting the prompt into claude.ai would help.
    fallback_helps: bool,
}

impl Recorder {
    pub fn phase(&self) -> Phase {
        match &*self.running.lock().unwrap() {
            None => Phase::Idle,
            Some(r) if r.stdin.is_none() => Phase::Stopping,
            Some(r) if r.session.is_none() => Phase::Starting,
            Some(_) => Phase::Recording,
        }
    }

    pub fn jobs(&self) -> usize {
        self.jobs.load(Ordering::SeqCst)
    }
}

/// The bundled CLI. Tauri puts `externalBin` sidecars next to the app's executable
/// (Minutely.app/Contents/MacOS/notes, or target/debug/notes in development).
fn sidecar() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("can't find the app's executable: {e}"))?;
    Ok(exe.with_file_name("notes"))
}

pub fn start(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<Recorder>();
    let mut running = state.running.lock().unwrap();
    if running.is_some() {
        return Ok(());
    }
    let mut child = Command::new(sidecar()?)
        .args(["record", "--events"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't run the notes sidecar: {e}"))?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    *running = Some(Running { stdin: child.stdin.take(), session: None, quitting: false });
    drop(running);
    crate::refresh_tray(app);

    // The recorder's log; it also goes to recorder.log in the session folder.
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            eprintln!("notes: {line}");
        }
    });

    let app = app.clone();
    thread::spawn(move || {
        let mut stopped = None;
        let mut error = None;
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            match serde_json::from_str::<Event>(&line) {
                Ok(Event::Started { session }) => {
                    eprintln!("minutely: recording to {}", session.display());
                    if let Some(r) = app.state::<Recorder>().running.lock().unwrap().as_mut() {
                        r.session = Some(session);
                    }
                    crate::refresh_tray(&app);
                }
                // Step 4 turns these into an icon warning and a notification.
                Ok(Event::Silence { track, seconds }) => eprintln!("minutely: no audio from {track} for {seconds}s"),
                Ok(Event::AudioBack { track }) => eprintln!("minutely: audio from {track} is back"),
                Ok(Event::Stopped { session, me_seconds, others_seconds }) => {
                    eprintln!("minutely: stopped (me {me_seconds}s, others {others_seconds}s)");
                    stopped = Some(session);
                }
                Ok(Event::Error { message }) => error = Some(message),
                Err(_) => eprintln!("minutely: unexpected recorder output: {line}"),
            }
        }
        let status = child.wait();
        let quitting = app
            .state::<Recorder>()
            .running
            .lock()
            .unwrap()
            .take()
            .is_some_and(|r| r.quitting);
        crate::refresh_tray(&app);

        match (stopped, error) {
            (_, Some(message)) => show_error(&app, "Couldn't record", &message),
            (Some(session), None) => {
                if !quitting {
                    process(&app, session);
                }
            }
            (None, None) => show_error(
                &app,
                "The recorder stopped unexpectedly",
                &format!("{status:?}. If a session folder was made, its recorder.log says more."),
            ),
        }
    });
    Ok(())
}

/// Asks the recorder to stop. It finishes its files and then reports `stopped`.
pub fn stop(app: &AppHandle) {
    if let Some(r) = app.state::<Recorder>().running.lock().unwrap().as_mut() {
        if let Some(mut stdin) = r.stdin.take() {
            let _ = stdin.write_all(b"stop\n");
            // Dropping stdin closes it, which stops the recorder too.
        }
    }
    crate::refresh_tray(app);
}

/// Quit: stop a recording first and wait (briefly) for its files to be finished.
/// The session is kept but not transcribed.
pub fn quit(app: &AppHandle) {
    let recording = match app.state::<Recorder>().running.lock().unwrap().as_mut() {
        Some(r) => {
            r.quitting = true;
            true
        }
        None => false,
    };
    if !recording {
        app.exit(0);
        return;
    }
    stop(app);
    // Wait off the main thread: the recorder thread needs it to update the tray.
    let app = app.clone();
    thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.state::<Recorder>().phase() != Phase::Idle && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
        }
        app.exit(0);
    });
}

/// After Stop: transcribe, then write notes, then open them.
/// Step 3 replaces this with a queue and notifications.
fn process(app: &AppHandle, session: PathBuf) {
    let state = app.state::<Recorder>();
    state.jobs.fetch_add(1, Ordering::SeqCst);
    crate::refresh_tray(app);
    let app = app.clone();
    thread::spawn(move || {
        let outcome = transcribe_and_summarise(&session);
        app.state::<Recorder>().jobs.fetch_sub(1, Ordering::SeqCst);
        crate::refresh_tray(&app);
        match outcome {
            Ok(Some(file)) => {
                eprintln!("minutely: notes written to {}", file.display());
                if let Err(e) = app.opener().open_path(file.to_string_lossy(), None::<&str>) {
                    eprintln!("minutely: can't open {}: {e}", file.display());
                }
            }
            Ok(None) => show_info(&app, "Nothing was heard", "The recording has no speech, so no notes were written."),
            Err(message) => show_error(&app, "Notes failed", &message),
        }
    });
}

/// `Ok(None)` when the transcript is empty.
fn transcribe_and_summarise(session: &Path) -> Result<Option<PathBuf>, String> {
    let transcript = run_job("transcribe", session)?;
    if !transcript.ok {
        return Err(format!("Transcription failed: {}", transcript.error.unwrap_or_default()));
    }
    if transcript.empty {
        return Ok(None);
    }
    let notes = run_job("summarise", session)?;
    if !notes.ok {
        let mut message = format!("{}\n\nThe transcript is saved in {}.", notes.error.unwrap_or_default(), session.display());
        if notes.fallback_helps {
            message += "\nTo write the notes by hand: notes prompt <session> | pbcopy, then paste into claude.ai.";
        }
        return Err(message);
    }
    notes.file.map(Some).ok_or_else(|| "summarise reported success but no file".into())
}

/// Runs `notes <command> <session> --json` and reads its last stdout line.
fn run_job(command: &str, session: &Path) -> Result<JobResult, String> {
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
    serde_json::from_str(last)
        .map_err(|_| format!("notes {command} exited with {} and no result line", output.status))
}

pub(crate) fn show_error(app: &AppHandle, title: &str, message: &str) {
    show_dialog(app, title, message, MessageDialogKind::Error);
}

fn show_info(app: &AppHandle, title: &str, message: &str) {
    show_dialog(app, title, message, MessageDialogKind::Info);
}

fn show_dialog(app: &AppHandle, title: &str, message: &str, kind: MessageDialogKind) {
    eprintln!("minutely: {title}: {message}");
    // An accessory app's dialog would otherwise open behind the frontmost app.
    #[cfg(target_os = "macos")]
    let _ = app.show();
    app.dialog().message(message).title(title).kind(kind).show(|_| {});
}
