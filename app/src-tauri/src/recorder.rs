//! The `notes` sidecar's recorder: `notes record --events`. After it stops, the
//! session goes to the job queue (jobs.rs) for a transcript and notes.
//!
//! The recorder is never killed. It stops when it reads `stop` on stdin or when
//! stdin closes, so even if this app crashes the WAV files are finished properly.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::jobs::{self, Jobs};
use crate::notify;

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
}

struct Running {
    /// Taken (and so closed) when Stop is sent.
    stdin: Option<ChildStdin>,
    /// Set by the `started` event, with when it came.
    session: Option<PathBuf>,
    started_at: Option<Instant>,
    /// Quit was chosen: don't transcribe after the recorder stops.
    quitting: bool,
    /// No call audio for 30 seconds or more: only the mic is being recorded.
    others_silent: bool,
    /// The mic has delivered nothing for 15 seconds or more, even after a restart.
    mic_silent: bool,
    /// The recorder stopped itself after a long silence on both tracks.
    auto_stopped: bool,
    /// Stopped because the Teams call ended ("Stop when the call ends").
    call_ended: bool,
    /// The meeting in the calendar, for the scratchpad.
    calendar: Calendar,
    /// Started on its own when you joined a Teams meeting ("Start automatically").
    automatic: bool,
}

/// Where the recording's calendar lookup is.
#[derive(Clone, Debug, Default)]
pub enum Calendar {
    /// "Use my calendar" is off.
    #[default]
    Off,
    Looking,
    /// What the recorder sent, or what Change wrote since.
    Ready(EventFile),
}

/// The parts of the session's `event.json` the app uses (CalendarLookup.swift writes it).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct EventFile {
    pub event: Option<CalendarEvent>,
    pub picked_by: Option<String>,
    pub ambiguous: bool,
    pub choices: Vec<CalendarEvent>,
    pub error: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct CalendarEvent {
    pub title: String,
    /// ISO 8601 with an offset.
    pub start: String,
    pub end: String,
    pub teams: bool,
    pub attendees: Vec<serde_json::Value>,
}

/// One line of `notes record --events` output. Unknown fields are ignored.
#[derive(Deserialize, Debug)]
#[serde(tag = "event", rename_all = "kebab-case")]
enum Event {
    Started {
        session: PathBuf,
        /// A calendar lookup started too.
        #[serde(default)]
        calendar: bool,
    },
    /// The calendar lookup ended: the session's event.json.
    Calendar { calendar: EventFile },
    Silence { track: String, seconds: u64 },
    AudioBack { track: String },
    /// A track's length doesn't match the time it covers: it's being saved at the wrong speed.
    OutOfStep { track: String, seconds: u64 },
    AutoStop { seconds: u64 },
    Stopped { session: PathBuf, me_seconds: f64, others_seconds: f64 },
    Error { message: String },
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

    /// Recording, but nothing has come from the call for a while.
    pub fn others_silent(&self) -> bool {
        self.running.lock().unwrap().as_ref().is_some_and(|r| r.others_silent)
    }

    /// Recording, but the mic has stopped delivering audio.
    pub fn mic_silent(&self) -> bool {
        self.running.lock().unwrap().as_ref().is_some_and(|r| r.mic_silent)
    }

    /// The session being recorded and how long it has been going, once it has started.
    /// Still there while stopping, so the scratchpad's last words are saved.
    pub fn calendar(&self) -> Calendar {
        self.running.lock().unwrap().as_ref().map(|r| r.calendar.clone()).unwrap_or_default()
    }

    pub(crate) fn set_calendar(&self, calendar: Calendar) {
        self.update(|r| r.calendar = calendar);
    }

    pub fn session_clock(&self) -> Option<(PathBuf, Duration)> {
        let running = self.running.lock().unwrap();
        let r = running.as_ref()?;
        Some((r.session.clone()?, r.started_at?.elapsed()))
    }

    fn update(&self, f: impl FnOnce(&mut Running)) {
        if let Some(r) = self.running.lock().unwrap().as_mut() {
            f(r);
        }
    }
}

/// The silence notification's identifier, so it can be taken away again.
const SILENCE_ID: &str = "silence:";
/// The same for the mic.
const MIC_ID: &str = "mic:";
/// A track being saved at the wrong speed.
const SPEED_ID: &str = "speed:";
/// Recording without the models.
const MODELS_ID: &str = "models:";

/// The bundled CLI. Tauri puts `externalBin` sidecars next to the app's executable
/// (Minutely.app/Contents/MacOS/notes, or target/debug/notes in development).
pub(crate) fn sidecar() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("can't find the app's executable: {e}"))?;
    Ok(exe.with_file_name("notes"))
}

/// A recording stopped this soon after starting on its own, with no bullets, was a mistake.
const MISTAKE: Duration = Duration::from_secs(30);

/// Starts recording by hand. During a call, with the meeting the call was worked out to be
/// (or none), rather than one picked by its time alone.
pub fn start(app: &AppHandle) -> Result<(), String> {
    start_with(app, crate::calls::preset_for_call(app), false)
}

/// Starts recording. `event` is the session's event.json when the meeting is
/// already known (from the prompt to record), so the recorder doesn't look it up.
pub fn start_with(app: &AppHandle, event: Option<serde_json::Value>, automatic: bool) -> Result<(), String> {
    let state = app.state::<Recorder>();
    let mut running = state.running.lock().unwrap();
    if running.is_some() {
        return Ok(());
    }
    let mut command = Command::new(sidecar()?);
    command.args(["record", "--events"]);
    if let Some(event) = event {
        command.arg("--event-json").arg(event.to_string());
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't run the notes sidecar: {e}"))?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    *running = Some(Running {
        stdin: child.stdin.take(),
        session: None,
        started_at: None,
        quitting: false,
        others_silent: false,
        mic_silent: false,
        auto_stopped: false,
        call_ended: false,
        calendar: Calendar::Off,
        automatic,
    });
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
                Ok(Event::Started { session, calendar }) => {
                    eprintln!("minutely: recording to {}", session.display());
                    app.state::<Recorder>().update(|r| {
                        r.session = Some(session);
                        r.started_at = Some(Instant::now());
                        r.calendar = if calendar { Calendar::Looking } else { Calendar::Off };
                    });
                    crate::refresh_tray(&app);
                    crate::calls::recording_started(&app);
                    crate::scratchpad::begin(&app);
                    crate::meetings::changed(&app);
                    // Recording goes ahead (a lost meeting is worse); it's transcribed once they're downloaded.
                    if app.state::<crate::settings::Prefs>().models_missing() {
                        notify::post(
                            MODELS_ID,
                            "Recording, but the models aren't downloaded",
                            "This meeting is transcribed once you download them. Click to open Settings.",
                        );
                    }
                }
                Ok(Event::Calendar { calendar }) => {
                    // The recorder logs the outcome without the title.
                    app.state::<Recorder>().set_calendar(Calendar::Ready(calendar));
                    crate::scratchpad::update(&app);
                }
                Ok(Event::Silence { track, seconds }) if track == "me" => {
                    eprintln!("minutely: no audio from the mic for {seconds}s");
                    app.state::<Recorder>().update(|r| r.mic_silent = true);
                    crate::refresh_tray(&app);
                    notify::post(
                        MIC_ID,
                        "Your mic isn't being recorded",
                        &format!(
                            "Nothing has come from the microphone for {seconds} seconds, so what you say is missing \
                             from the recording. Click for what to check."
                        ),
                    );
                }
                Ok(Event::AudioBack { track }) if track == "me" => {
                    eprintln!("minutely: audio from the mic is back");
                    app.state::<Recorder>().update(|r| r.mic_silent = false);
                    crate::refresh_tray(&app);
                    notify::remove(MIC_ID);
                }
                Ok(Event::Silence { track, seconds }) => {
                    eprintln!("minutely: no audio from {track} for {seconds}s");
                    app.state::<Recorder>().update(|r| r.others_silent = true);
                    crate::refresh_tray(&app);
                    // In `tauri dev` there's no fallback: a dialog mid-call would be worse than the icon.
                    notify::post(
                        SILENCE_ID,
                        "No call audio",
                        &format!(
                            "Nothing has come from the call for {seconds} seconds, so only your mic is being recorded. \
                             Click for what to check."
                        ),
                    );
                }
                Ok(Event::AudioBack { track }) => {
                    eprintln!("minutely: audio from {track} is back");
                    app.state::<Recorder>().update(|r| r.others_silent = false);
                    crate::refresh_tray(&app);
                    notify::remove(SILENCE_ID);
                }
                Ok(Event::OutOfStep { track, seconds }) => {
                    eprintln!("minutely: {track} is {seconds}s out of step with the clock");
                    let whose = if track == "me" { "Your mic" } else { "The call" };
                    notify::post(
                        SPEED_ID,
                        "This recording may not be usable",
                        &format!("{whose} is being recorded at the wrong speed. Click for what to do."),
                    );
                }
                Ok(Event::AutoStop { seconds }) => {
                    eprintln!("minutely: silent for {seconds}s, the recorder is stopping itself");
                    // Dropping stdin shows "stopping" until the files are finished.
                    app.state::<Recorder>().update(|r| {
                        r.auto_stopped = true;
                        r.stdin = None;
                    });
                    crate::refresh_tray(&app);
                }
                Ok(Event::Stopped { session, me_seconds, others_seconds }) => {
                    eprintln!("minutely: stopped (me {me_seconds}s, others {others_seconds}s)");
                    stopped = Some(session);
                }
                Ok(Event::Error { message }) => error = Some(message),
                Err(_) => eprintln!("minutely: unexpected recorder output: {line}"),
            }
        }
        let status = child.wait();
        let ended = app.state::<Recorder>().running.lock().unwrap().take();
        let quitting = ended.as_ref().is_some_and(|r| r.quitting);
        let auto_stopped = ended.as_ref().is_some_and(|r| r.auto_stopped);
        let call_ended = ended.as_ref().is_some_and(|r| r.call_ended);
        let mistake = ended.as_ref().is_some_and(|r| r.automatic && r.started_at.is_none_or(|t| t.elapsed() < MISTAKE));
        crate::refresh_tray(&app);
        crate::scratchpad::close(&app);
        crate::meetings::changed(&app);
        notify::remove(SILENCE_ID);
        notify::remove(MIC_ID);
        notify::remove(SPEED_ID);
        crate::calls::recording_ended(&app, mistake);

        match (stopped, error) {
            (_, Some(message)) => show_error(&app, "Couldn't record", &message),
            (Some(session), None) if mistake && !has_bullets(&session) => {
                // Started on its own and stopped at once: as if it never happened.
                eprintln!("minutely: discarded {}, stopped within {}s of starting on its own", session.display(), MISTAKE.as_secs());
                if let Err(e) = std::fs::remove_dir_all(&session) {
                    eprintln!("minutely: can't delete {}: {e}", session.display());
                }
                crate::meetings::changed(&app);
            }
            (Some(session), None) => {
                if !quitting {
                    jobs::enqueue(&app, jobs::Job::Recorded(session));
                }
                if auto_stopped {
                    let minutes = auto_stop_minutes();
                    notify::post(
                        "auto-stop:",
                        "Recording stopped",
                        &format!("Nothing was heard for {minutes}, so the meeting seemed to be over. Notes are on the way."),
                    );
                } else if call_ended && !quitting {
                    notify::post("auto-stop:", "Recording stopped", "The call ended. Notes are on the way.");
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

/// Whether anything was typed in the scratchpad.
fn has_bullets(session: &std::path::Path) -> bool {
    std::fs::read_to_string(session.join("bullets.md")).is_ok_and(|t| t.chars().any(|c| c.is_alphanumeric()))
}

/// "10 minutes", for the auto-stop notification. The sidecar reads the same
/// variable, which shortens the limit for testing.
fn auto_stop_minutes() -> String {
    let seconds: u64 = std::env::var("MINUTELY_AUTO_STOP_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
    match seconds {
        0..60 => format!("{seconds} seconds"),
        60..120 => "a minute".to_string(),
        _ => format!("{} minutes", seconds / 60),
    }
}

impl Phase {
    /// For the notes window's Record button.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Starting => "starting",
            Phase::Recording => "recording",
            Phase::Stopping => "stopping",
        }
    }
}

/// The notes window's Record button: what it shows.
#[tauri::command]
pub fn recording_phase(app: AppHandle) -> &'static str {
    app.state::<Recorder>().phase().name()
}

/// The notes window's Record button: does what the hotkey does.
#[tauri::command]
pub fn toggle_recording(app: AppHandle) {
    toggle(&app);
}

/// The hotkey: start when idle, stop while starting or recording.
pub fn toggle(app: &AppHandle) {
    match app.state::<Recorder>().phase() {
        Phase::Idle => {
            if let Err(message) = start(app) {
                show_error(app, "Couldn't record", &message);
            }
        }
        Phase::Starting | Phase::Recording => stop(app),
        Phase::Stopping => {}
    }
}

/// Clicking the "No call audio" notification.
pub fn explain_silence(app: &AppHandle) {
    show_info(
        app,
        "No call audio",
        "Minutely records the call from Teams. Nothing has come from it, so only your mic is in the recording.\n\n\
         • The others may simply be quiet: the warning goes away when they speak.\n\
         • The call must play through this Mac, not a phone or another device.\n\
         • System Settings → Privacy & Security → Screen & System Audio Recording: Minutely must be allowed \
         under System Audio Recording Only.",
    );
}

/// Clicking the "Your mic isn't being recorded" notification.
pub fn explain_mic(app: &AppHandle) {
    show_info(
        app,
        "Your mic isn't being recorded",
        "Minutely has stopped getting sound from the microphone. It restarts the mic on its own, \
         and the warning goes away once sound comes through again.\n\n\
         • Check that an input is selected in System Settings → Sound → Input.\n\
         • If you just plugged in or unplugged a headset, give it a few seconds.\n\
         • If it doesn't come back, stop and start the recording again.",
    );
}

/// Clicking the "This recording may not be usable" notification.
pub fn explain_speed(app: &AppHandle) {
    show_info(
        app,
        "This recording may not be usable",
        "The sound is being saved at the wrong speed, so it may not be transcribed. \
         This can happen with a headset that changes its audio quality during calls.\n\n\
         • Switch to another speaker or headset in Teams and in System Settings → Sound.\n\
         • Then stop this recording and start a new one.\n\
         • Keep the recording you stopped: it can often be repaired.",
    );
}

/// Stops a recording because its Teams call ended, and says so.
pub fn stop_after_call(app: &AppHandle) {
    app.state::<Recorder>().update(|r| r.call_ended = r.stdin.is_some());
    stop(app);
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

/// Quit. If notes are still being written, ask first: queued sessions keep their
/// recordings but get no notes. A recording is stopped and its files finished;
/// that session is kept but not transcribed.
pub fn quit(app: &AppHandle) {
    let pending = app.state::<Jobs>().pending();
    if pending == 0 {
        return quit_now(app);
    }
    let meetings = if pending == 1 { "1 meeting".to_string() } else { format!("{pending} meetings") };
    #[cfg(target_os = "macos")]
    let _ = app.show();
    let handle = app.clone();
    app.dialog()
        .message(format!(
            "Notes are still being written for {meetings}. If you quit now, the recordings are kept, \
             but you'll have to make the notes with `notes transcribe` and `notes summarise`."
        ))
        .title("Quit Minutely?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Quit".into(), "Keep running".into()))
        .show(move |quit| {
            if quit {
                quit_now(&handle);
            }
        });
}

fn quit_now(app: &AppHandle) {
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

pub(crate) fn show_error(app: &AppHandle, title: &str, message: &str) {
    show_dialog(app, title, message, MessageDialogKind::Error);
}

pub(crate) fn show_info(app: &AppHandle, title: &str, message: &str) {
    show_dialog(app, title, message, MessageDialogKind::Info);
}

fn show_dialog(app: &AppHandle, title: &str, message: &str, kind: MessageDialogKind) {
    eprintln!("minutely: {title}: {message}");
    // An accessory app's dialog would otherwise open behind the frontmost app.
    #[cfg(target_os = "macos")]
    let _ = app.show();
    app.dialog().message(message).title(title).kind(kind).show(|_| {});
}
