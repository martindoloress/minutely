//! Dictation (milestone 7): hold the dictation hotkey (`⌥Space`), speak, let go,
//! and what you said is pasted at the cursor. A double press keeps it listening
//! hands-free until the next press; Esc throws it away.
//!
//! The `notes dictate` sidecar does the mic and whisper. It runs while Dictation is
//! on, gets `start`, `stop` and `cancel` on stdin and answers with JSON events.
//! When this app exits its stdin closes, and it stops itself and its server.

use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::notify;
use crate::recorder::{self, Phase, Recorder};

/// Shorter than this, a press is a tap: half of a double press, not speech.
const TAP: Duration = Duration::from_millis(300);
/// A second tap within this of the first one's release latches hands-free.
const DOUBLE: Duration = Duration::from_millis(400);
const ESCAPE: &str = "Escape";
const NOTE_ID: &str = "dictation:";

/// What a key press means, from presses and releases alone.
#[derive(Debug, Default)]
pub(crate) struct Keys {
    /// Listening since this press.
    pressed: Option<Instant>,
    /// Listening hands-free: letting go doesn't stop it, the next press does.
    latched: bool,
    /// When the last tap was let go.
    last_tap: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Nothing,
    Start,
    Stop,
    Cancel,
}

impl Keys {
    pub(crate) fn listening(&self) -> bool {
        self.pressed.is_some()
    }

    pub(crate) fn pressed(&mut self, now: Instant) -> Action {
        if self.latched {
            *self = Keys::default();
            return Action::Stop;
        }
        if self.pressed.is_some() {
            return Action::Nothing; // a repeat while held
        }
        if self.last_tap.take().is_some_and(|t| now.duration_since(t) <= DOUBLE) {
            self.latched = true;
        }
        self.pressed = Some(now);
        Action::Start
    }

    pub(crate) fn released(&mut self, now: Instant) -> Action {
        if self.latched {
            return Action::Nothing;
        }
        let Some(since) = self.pressed.take() else { return Action::Nothing };
        if now.duration_since(since) < TAP {
            self.last_tap = Some(now);
            Action::Cancel
        } else {
            Action::Stop
        }
    }

    pub(crate) fn escape(&mut self) -> Action {
        if self.pressed.is_none() {
            return Action::Nothing;
        }
        *self = Keys::default();
        Action::Cancel
    }
}

/// What the pill and the tray show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Idle,
    Listening,
    Transcribing,
}

#[derive(Default)]
pub struct Dictation {
    inner: Mutex<Inner>,
    /// Held while Esc is registered or let go. Never taken inside a shortcut
    /// handler: registering waits on the main thread, where handlers run.
    escape: Mutex<bool>,
}

#[derive(Default)]
struct Inner {
    stdin: Option<ChildStdin>,
    keys: Keys,
    /// The hotkey registered now, if any.
    hotkey: Option<String>,
    status: Option<Status>,
}

impl Dictation {
    pub fn status(&self) -> Status {
        self.inner.lock().unwrap().status.unwrap_or(Status::Idle)
    }
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum Event {
    Listening {
        #[serde(rename = "openMs")]
        open_ms: u64,
    },
    Level {
        level: f64,
    },
    /// What whisper has heard so far, for the pill's caption.
    Partial {
        text: String,
    },
    Transcribing,
    Text {
        text: String,
        ms: u64,
    },
    Cancelled,
    Ready,
    Error {
        message: String,
    },
}

/// What the pill shows: the dictation's status, or how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Shown {
    Idle,
    Listening,
    Transcribing,
    /// Pasted at the cursor.
    Pasted,
    /// Left on the clipboard: no Accessibility, so no ⌘V for you.
    Copied,
    Error,
}

impl From<Status> for Shown {
    fn from(status: Status) -> Self {
        match status {
            Status::Idle => Shown::Idle,
            Status::Listening => Shown::Listening,
            Status::Transcribing => Shown::Transcribing,
        }
    }
}

/// How long the pill stays up after a dictation ends.
fn linger(shown: Shown) -> Duration {
    Duration::from_millis(match shown {
        Shown::Copied => 2500,
        Shown::Error => 4000,
        _ => 900,
    })
}

/// The pill's events. `message` is only for errors (never dictated text).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PillEvent {
    status: Shown,
    level: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

pub fn init(app: &AppHandle) {
    app.manage(Dictation::default());
    let settings = app.state::<crate::settings::Prefs>().get();
    if settings.dictation {
        if let Err(e) = enable(app, &settings.dictation_hotkey) {
            eprintln!("minutely: dictation: {e}");
        }
    }
}

/// Dictation's settings changed: start or stop the sidecar, swap the hotkey.
pub(crate) fn settings_changed(app: &AppHandle, old: &store::Settings, new: &store::Settings) -> Result<(), String> {
    match (old.dictation, new.dictation) {
        (_, false) => {
            disable(app);
            Ok(())
        }
        (false, true) => enable(app, &new.dictation_hotkey),
        (true, true) if old.dictation_hotkey != new.dictation_hotkey => {
            register(app, &new.dictation_hotkey)?;
            unregister(app, &old.dictation_hotkey);
            app.state::<Dictation>().inner.lock().unwrap().hotkey = Some(new.dictation_hotkey.clone());
            Ok(())
        }
        _ => Ok(()),
    }
}

fn enable(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    if app.state::<crate::settings::Prefs>().get().hotkey == hotkey {
        return Err(format!("{hotkey} already starts and stops recording."));
    }
    register(app, hotkey)?;
    app.state::<Dictation>().inner.lock().unwrap().hotkey = Some(hotkey.to_string());
    crate::pill::create(app);
    spawn(app);
    Ok(())
}

fn disable(app: &AppHandle) {
    let state = app.state::<Dictation>();
    let mut inner = state.inner.lock().unwrap();
    if let Some(hotkey) = inner.hotkey.take() {
        unregister(app, &hotkey);
    }
    // Closing stdin stops `notes dictate` and its server.
    inner.stdin = None;
    inner.keys = Keys::default();
    inner.status = None;
    drop(inner);
    sync_escape(app);
}

fn register(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
    let shortcut: Shortcut = hotkey.parse().map_err(|_| format!("{hotkey} isn't a key combination Minutely can use."))?;
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _shortcut, event| {
            let now = Instant::now();
            let state = app.state::<Dictation>();
            let action = {
                let mut inner = state.inner.lock().unwrap();
                match event.state {
                    ShortcutState::Pressed => inner.keys.pressed(now),
                    ShortcutState::Released => inner.keys.released(now),
                }
            };
            act(app, action);
        })
        .map_err(|e| format!("Couldn't use {hotkey}: another app may have it ({e})."))
}

fn unregister(app: &AppHandle, hotkey: &str) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    if let Err(e) = app.global_shortcut().unregister(hotkey) {
        eprintln!("minutely: dictation: can't let go of {hotkey}: {e}");
    }
}

/// Esc is taken from other apps only while listening. Reads the state when it
/// runs, so the last of several calls leaves it right.
fn sync_escape(app: &AppHandle) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let state = app.state::<Dictation>();
    let mut registered = state.escape.lock().unwrap();
    let on = state.inner.lock().unwrap().keys.listening();
    if *registered == on {
        return;
    }
    *registered = on;
    if !on {
        return unregister(app, ESCAPE);
    }
    let result = app.global_shortcut().on_shortcut(ESCAPE, |app, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            let action = app.state::<Dictation>().inner.lock().unwrap().keys.escape();
            act(app, action);
        }
    });
    if let Err(e) = result {
        eprintln!("minutely: dictation: can't use Esc to cancel: {e}");
        *registered = false;
    }
}

fn act(app: &AppHandle, action: Action) {
    match action {
        Action::Nothing => {}
        Action::Start => {
            if app.state::<Recorder>().phase() != Phase::Idle {
                app.state::<Dictation>().inner.lock().unwrap().keys = Keys::default();
                finish(app, Shown::Error, Some("Dictation is off while recording. Stop the recording to dictate.".into()));
                notify::post(NOTE_ID, "Dictation is off while recording", "Stop the recording to dictate.");
                return;
            }
            if send(app, "start") {
                crate::pill::caption(app, "");
                show(app, Status::Listening, 0.0);
                // Registering a shortcut from inside a shortcut's handler waits on
                // the main thread, which is running the handler.
                let app = app.clone();
                thread::spawn(move || sync_escape(&app));
            }
        }
        Action::Stop | Action::Cancel => {
            send(app, if action == Action::Stop { "stop" } else { "cancel" });
            show(app, if action == Action::Stop { Status::Transcribing } else { Status::Idle }, 0.0);
            let app = app.clone();
            thread::spawn(move || sync_escape(&app));
        }
    }
}

/// Sends a command, starting the sidecar first if it isn't running.
fn send(app: &AppHandle, command: &str) -> bool {
    let state = app.state::<Dictation>();
    let mut inner = state.inner.lock().unwrap();
    if inner.stdin.is_none() {
        drop(inner);
        spawn(app);
        inner = state.inner.lock().unwrap();
    }
    let Some(stdin) = inner.stdin.as_mut() else { return false };
    if stdin.write_all(format!("{command}\n").as_bytes()).and_then(|_| stdin.flush()).is_err() {
        inner.stdin = None;
        inner.keys = Keys::default();
        return false;
    }
    true
}

/// Sets the status; true if it changed.
fn set_status(app: &AppHandle, status: Status) -> bool {
    let state = app.state::<Dictation>();
    let mut inner = state.inner.lock().unwrap();
    let changed = inner.status != Some(status);
    inner.status = Some(status);
    changed
}

/// Ends a dictation with how it went, left on the pill for a moment.
fn finish(app: &AppHandle, shown: Shown, message: Option<String>) {
    let changed = set_status(app, Status::Idle);
    crate::pill::update(app, PillEvent { status: shown, level: 0.0, message });
    crate::pill::show(app);
    crate::pill::hide_after(app, linger(shown));
    if changed {
        crate::refresh_tray(app);
    }
}

fn show(app: &AppHandle, status: Status, level: f64) {
    let changed = set_status(app, status);
    crate::pill::update(app, PillEvent { status: status.into(), level, message: None });
    if changed {
        if status == Status::Idle {
            crate::pill::hide(app);
        } else {
            crate::pill::show(app);
        }
        crate::refresh_tray(app);
    }
}

fn spawn(app: &AppHandle) {
    let state = app.state::<Dictation>();
    let mut inner = state.inner.lock().unwrap();
    if inner.stdin.is_some() {
        return;
    }
    let exe = match recorder::sidecar() {
        Ok(exe) => exe,
        Err(e) => return eprintln!("minutely: dictation: {e}"),
    };
    let child = Command::new(exe)
        .arg("dictate")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return eprintln!("minutely: dictation: can't run the notes sidecar: {e}"),
    };
    inner.stdin = child.stdin.take();
    drop(inner);
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");

    // Its log has no audio or text in it.
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            eprintln!("notes: {line}");
        }
    });

    let app = app.clone();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            match serde_json::from_str::<Event>(&line) {
                Ok(Event::Listening { open_ms }) => eprintln!("minutely: dictation: mic open in {open_ms} ms"),
                Ok(Event::Level { level }) => {
                    if app.state::<Dictation>().inner.lock().unwrap().keys.listening() {
                        show(&app, Status::Listening, level);
                    }
                }
                Ok(Event::Partial { text }) => {
                    if app.state::<Dictation>().inner.lock().unwrap().keys.listening() {
                        crate::pill::caption(&app, &text);
                    }
                }
                Ok(Event::Transcribing) => show(&app, Status::Transcribing, 0.0),
                Ok(Event::Text { text, ms }) => {
                    // The length, never the text: no transcript in the logs.
                    eprintln!("minutely: dictation: {} characters in {ms} ms", text.chars().count());
                    if text.is_empty() {
                        show(&app, Status::Idle, 0.0);
                    } else {
                        crate::history::add(&app, &text);
                        // Shown first: pasting waits to put the clipboard back.
                        let shown = if crate::paste::can_paste() { Shown::Pasted } else { Shown::Copied };
                        finish(&app, shown, None);
                        crate::paste::text(&app, &text);
                    }
                }
                Ok(Event::Cancelled) | Ok(Event::Ready) => {}
                Ok(Event::Error { message }) => {
                    eprintln!("minutely: dictation: {message}");
                    app.state::<Dictation>().inner.lock().unwrap().keys = Keys::default();
                    finish(&app, Shown::Error, Some(message.clone()));
                    sync_escape(&app);
                    notify::post(NOTE_ID, "Couldn't dictate", &message);
                }
                Err(_) => eprintln!("minutely: dictation: unexpected output from notes dictate"),
            }
        }
        let status = child.wait();
        eprintln!("minutely: dictation: notes dictate exited ({status:?})");
        let state = app.state::<Dictation>();
        let mut inner = state.inner.lock().unwrap();
        inner.stdin = None;
        inner.keys = Keys::default();
        drop(inner);
        show(&app, Status::Idle, 0.0);
        sync_escape(&app);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn hold_to_talk() {
        let t = Instant::now();
        let mut k = Keys::default();
        assert_eq!(k.pressed(t), Action::Start);
        assert_eq!(k.pressed(at(t, 500)), Action::Nothing); // key repeat
        assert_eq!(k.released(at(t, 2000)), Action::Stop);
        assert!(!k.listening());
        assert_eq!(k.released(at(t, 2100)), Action::Nothing);
    }

    #[test]
    fn a_tap_is_thrown_away() {
        let t = Instant::now();
        let mut k = Keys::default();
        assert_eq!(k.pressed(t), Action::Start);
        assert_eq!(k.released(at(t, 100)), Action::Cancel);
        // Long after: an ordinary hold.
        assert_eq!(k.pressed(at(t, 2000)), Action::Start);
        assert_eq!(k.released(at(t, 3000)), Action::Stop);
    }

    #[test]
    fn double_press_is_hands_free() {
        let t = Instant::now();
        let mut k = Keys::default();
        k.pressed(t);
        assert_eq!(k.released(at(t, 100)), Action::Cancel);
        assert_eq!(k.pressed(at(t, 300)), Action::Start);
        assert_eq!(k.released(at(t, 400)), Action::Nothing);
        assert!(k.listening());
        assert_eq!(k.pressed(at(t, 20_000)), Action::Stop);
        assert!(!k.listening());
        // The release of that stopping press does nothing.
        assert_eq!(k.released(at(t, 20_100)), Action::Nothing);
    }

    #[test]
    fn slow_second_tap_isnt_a_double() {
        let t = Instant::now();
        let mut k = Keys::default();
        k.pressed(t);
        k.released(at(t, 100));
        assert_eq!(k.pressed(at(t, 1000)), Action::Start);
        assert_eq!(k.released(at(t, 1100)), Action::Cancel);
    }

    #[test]
    fn escape_cancels_only_while_listening() {
        let t = Instant::now();
        let mut k = Keys::default();
        assert_eq!(k.escape(), Action::Nothing);
        k.pressed(t);
        assert_eq!(k.escape(), Action::Cancel);
        assert_eq!(k.released(at(t, 2000)), Action::Nothing);
        // Hands-free, too.
        k.pressed(at(t, 3000));
        k.released(at(t, 3100));
        k.pressed(at(t, 3200));
        assert_eq!(k.escape(), Action::Cancel);
        assert_eq!(k.pressed(at(t, 9000)), Action::Start);
    }
}
