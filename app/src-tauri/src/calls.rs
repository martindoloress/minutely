//! Milestone 5, step 5: the prompt to record when you join a Teams call.
//!
//! - The day's events: `notes calendar --json` at launch, on waking and once an
//!   hour, kept in memory only. The tray's Meetings submenu shows them.
//! - `notes watch --json` says when Teams starts and stops using the mic, which
//!   it does from the pre-join screen on. Mute doesn't change it.
//! - A new call is Teams taking the mic after at least 30 seconds without it
//!   (joining drops it for up to 18, and so do device changes), or after a
//!   recording was stopped while Teams was off it, or Teams opening another Join
//!   screen: it can keep the mic after one is closed. If Teams' Leave button went
//!   as the mic did, you left, and 5 seconds is enough. Each call is dealt with once:
//!   1. a Teams meeting in the day's list, from 5 minutes before its start until
//!      its end: "‹title› has started. Record it?";
//!   2. none: "You're on a Teams call. Record it?" at once, while one fresh
//!      lookup (30 seconds at most) finds the event for the recording.
//!   A Teams meeting is joined through its Join screen; a call you place or answer
//!   has none. So with Accessibility, a call that had no Join screen within
//!   `JOIN_SCREEN_WITHIN` isn't the meeting on at the time (case 2), and events of
//!   `LONGEST` or more (a whole day not marked all day) never count as on.
//!   With "Start automatically" a calendar meeting starts recording instead, with
//!   a notification to let everyone know and a Stop button. In case 2 it waits
//!   for the fresh lookup before starting or asking.
//! - "Stop when the call ends": a recording of a call stops once Teams has been
//!   without the mic for 5 seconds after
//!   you left, or 30 if it isn't known that you did. Only a recording made on a call: Teams had the
//!   mic when it started, or took it within 10 minutes. Others (in person, or the
//!   recap after a call) are left to the recorder's own stop after a long silence.
//! - Record starts the recording with the event already picked, so the recorder
//!   doesn't look it up again. So does starting by hand during a call, once it's
//!   been worked out.
//!
//! Titles and names stay out of the log.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::menu::{IsMenuItem, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Wry};

use crate::notify::{self, Buttons};
use crate::recorder::{self, sidecar, Phase, Recorder};
use crate::settings::Prefs;

/// Teams without the mic for this long: the call is over, and its recording stops.
/// Long enough for joining (16 to 18 seconds) and a device change.
const CALL_OVER: Duration = Duration::from_secs(30);
/// The same, when Teams' Leave button went too: that isn't joining or a device change.
const LEFT_FOR: Duration = Duration::from_secs(5);
/// The button and the mic go within a second or so of each other, in either order.
const LEFT_WITHIN: Duration = Duration::from_secs(10);
/// A recording started this long before joining is still the call's.
const JOIN_WITHIN: Duration = Duration::from_secs(10 * 60);
/// A meeting counts as on from this long before its start.
const EARLY: i64 = 5 * 60;
/// An event this long is a block of the day, not a meeting: never on by itself.
const LONGEST: i64 = 12 * 3600;
/// A call's own Join screen opens with it, within a few seconds of Teams taking the mic.
const JOIN_SCREEN_WITHIN: Duration = Duration::from_secs(10);
/// The longest a call waits for a fresh lookup (they take 15–20 seconds).
const FRESH_LOOKUP_SECONDS: u64 = 30;
const HOURLY: Duration = Duration::from_secs(3600);
/// After a failed lookup, the next try.
const RETRY: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Calls(Mutex<State>);

#[derive(Default)]
struct State {
    day: Day,
    /// Teams is using the mic.
    mic: bool,
    /// When Teams last let go of it.
    off_since: Option<Instant>,
    /// When Teams' Leave button last went away. None while it's there.
    left: Option<Instant>,
    /// The call under way, or just ended, once it's been seen.
    call: Option<Call>,
    calls: u64,
    /// `notes watch` is running and has said whether Teams has the mic. While it
    /// hasn't, "off" may be wrong, so nothing is stopped.
    watching: bool,
    /// The recording under way.
    recording: Option<Recording>,
}

#[derive(Clone, Copy)]
struct Recording {
    started: Instant,
    /// It's of a Teams call, so it ends with it.
    on_call: bool,
    /// The call it was started in, for its "Recording…" notification.
    call: Option<u64>,
}

/// What Minutely holds of today's calendar.
#[derive(Default, Clone)]
struct Day {
    /// The local date the events are for (yyyy-MM-dd).
    date: String,
    /// `notes calendar --json`'s events, in order.
    events: Vec<Value>,
    /// When the last good lookup ended ("10:42 am").
    synced: Option<String>,
    /// Why the last lookup failed.
    error: Option<String>,
    looking: bool,
    /// When the last lookup ended, good or not (wall clock, so sleep counts).
    last: Option<SystemTime>,
}

struct Call {
    id: u64,
    began: Instant,
    /// Its Join screen has been seen, so another one is another call.
    join_screen: bool,
    /// event.json for its recording. None: the recorder looks it up itself.
    preset: Option<Value>,
    /// A recording was started for it (here, or by hand): never prompt or start again.
    started: bool,
}

fn prompt_id(n: u64) -> String {
    format!("call:{n}")
}

fn recording_id(n: u64) -> String {
    format!("recording:{n}")
}

pub fn init(app: &AppHandle) {
    app.manage(Calls::default());
    let handle = app.clone();
    thread::spawn(move || schedule(&handle));
    let handle = app.clone();
    thread::spawn(move || watch(&handle));
    refresh_menu(app);
}

/// "Use my calendar": set in Settings, else on when the connector is connected.
fn calendar_on(app: &AppHandle) -> bool {
    let prefs = app.state::<Prefs>();
    prefs.get().use_calendar.unwrap_or(prefs.calendar_connected() == Some(true))
}

/// The same, but if it hangs on the setup checks (just after launch), waits up to `max` for them.
fn calendar_on_after_checks(app: &AppHandle, max: Duration) -> bool {
    let deadline = Instant::now() + max;
    while app.state::<Prefs>().get().use_calendar.is_none()
        && app.state::<Prefs>().calendar_connected().is_none()
        && Instant::now() < deadline
    {
        thread::sleep(Duration::from_millis(500));
    }
    calendar_on(app)
}

// MARK: the day's events

/// The lookup at launch, on waking and hourly. Checks once a minute; a minute
/// that took much longer on the wall clock means the Mac was asleep.
fn schedule(app: &AppHandle) {
    // Let the setup checks say whether the connector is connected first.
    calendar_on_after_checks(app, Duration::from_secs(60));
    let mut tick = SystemTime::now();
    loop {
        let now = SystemTime::now();
        let woke = now.duration_since(tick).unwrap_or_default() > Duration::from_secs(150);
        tick = now;
        if woke {
            eprintln!("minutely: awake again");
        }
        if calendar_on(app) && (woke || stale(app)) {
            sync(app, None);
        }
        thread::sleep(Duration::from_secs(60));
    }
}

/// No good lookup today, or the last one is an hour old; after a failure, 10 minutes.
fn stale(app: &AppHandle) -> bool {
    let calls = app.state::<Calls>();
    let state = calls.0.lock().unwrap();
    let day = &state.day;
    let wait = if day.date == today(unix_now()) && day.error.is_none() { HOURLY } else { RETRY };
    !day.looking && day.last.is_none_or(|t| SystemTime::now().duration_since(t).unwrap_or_default() >= wait)
}

/// Settings or the setup checks changed: the calendar may have been turned on or off.
pub fn settings_changed(app: &AppHandle) {
    if !calendar_on(app) {
        app.state::<Calls>().0.lock().unwrap().day = Day::default();
        refresh_menu(app);
        return;
    }
    refresh_menu(app);
    if stale(app) {
        let app = app.clone();
        thread::spawn(move || sync(&app, None));
    }
}

/// Sync calendar in the menu. A click while a lookup runs does nothing.
fn sync_clicked(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || sync(&app, None));
}

/// Runs the lookup and keeps what it found. If one is already running, waits
/// for it instead (up to `timeout`, or its own).
fn sync(app: &AppHandle, timeout: Option<u64>) {
    let calls = app.state::<Calls>();
    let already = {
        let mut state = calls.0.lock().unwrap();
        std::mem::replace(&mut state.day.looking, true)
    };
    if already {
        let deadline = Instant::now() + Duration::from_secs(timeout.unwrap_or(90));
        while calls.0.lock().unwrap().day.looking && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(250));
        }
        return;
    }
    refresh_menu(app);
    let started = Instant::now();
    let result = lookup(timeout);
    let now = unix_now();
    {
        let mut state = calls.0.lock().unwrap();
        let day = &mut state.day;
        day.looking = false;
        day.last = Some(SystemTime::now());
        match result {
            Ok(events) => {
                eprintln!("minutely: calendar synced, {} events ({}s)", events.len(), started.elapsed().as_secs());
                day.date = today(now);
                day.events = events;
                day.synced = Some(clock(now));
                day.error = None;
            }
            Err(e) => {
                eprintln!("minutely: calendar sync failed: {e}");
                if day.date != today(now) {
                    day.events.clear();
                    day.synced = None;
                }
                day.error = Some(e);
            }
        }
    }
    refresh_menu(app);
}

/// `notes calendar --json`: today's events.
fn lookup(timeout: Option<u64>) -> Result<Vec<Value>, String> {
    let mut command = Command::new(sidecar()?);
    command.args(["calendar", "--json"]);
    if let Some(seconds) = timeout {
        command.env("MINUTELY_CALENDAR_TIMEOUT", seconds.to_string());
    }
    let output = command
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
    Ok(reply["events"].as_array().cloned().unwrap_or_default())
}

/// Today's events, if the list is today's.
fn todays_events(app: &AppHandle, now: i64) -> Option<Vec<Value>> {
    let calls = app.state::<Calls>();
    let state = calls.0.lock().unwrap();
    (state.day.synced.is_some() && state.day.date == today(now)).then(|| state.day.events.clone())
}

// MARK: Teams and the mic

/// Runs `notes watch --json` for as long as the app runs, restarting it if it ends.
fn watch(app: &AppHandle) {
    loop {
        match Command::new(sidecar().unwrap_or_default())
            .args(["watch", "--json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
        {
            Ok(mut child) => {
                // Held open: the watcher exits when it closes, so it never outlives the app.
                let _stdin = child.stdin.take();
                let stdout = child.stdout.take().expect("piped stdout");
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
                    if event["event"] == "join-screen" {
                        join_screen_opened(app);
                    } else if event["event"] == "call" {
                        in_call_changed(app, event["on"].as_bool().unwrap_or(false));
                    } else if event["event"] == "mic" {
                        app.state::<Calls>().0.lock().unwrap().watching = true;
                        mic_changed(app, event["teams"].as_bool().unwrap_or(false));
                    }
                }
                let status = child.wait();
                eprintln!("minutely: notes watch ended ({status:?}), restarting it");
                app.state::<Calls>().0.lock().unwrap().watching = false;
                mic_changed(app, false);
            }
            Err(e) => eprintln!("minutely: can't run notes watch: {e}"),
        }
        thread::sleep(Duration::from_secs(10));
    }
}

/// Whether Teams taking the mic starts a new call: not when it let go of it
/// less than `CALL_OVER` ago (joining, or a device change, in the same call).
fn is_new_call(had_call: bool, off_for: Option<Duration>) -> bool {
    !had_call || off_for.is_none_or(|d| d >= CALL_OVER)
}

/// Whether a Join screen is of the call that just began, and not of another one:
/// Teams takes the mic as it opens, so it's seen within a few seconds.
fn is_its_join_screen(call: &Call) -> bool {
    !call.join_screen && call.began.elapsed() < JOIN_SCREEN_WITHIN
}

/// Whether call `n` came through a Join screen, as a meeting does, waiting for it up to
/// `JOIN_SCREEN_WITHIN` from the call's start. None when that can't be seen (no
/// Accessibility), or the call is over.
fn through_join_screen(app: &AppHandle, n: u64) -> Option<bool> {
    if !crate::paste::can_paste() {
        return None;
    }
    loop {
        {
            let calls = app.state::<Calls>();
            let state = calls.0.lock().unwrap();
            let call = state.call.as_ref().filter(|c| c.id == n)?;
            if call.join_screen || call.began.elapsed() >= JOIN_SCREEN_WITHIN {
                return Some(call.join_screen);
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// Teams opened a Join screen while it has the mic.
fn join_screen_opened(app: &AppHandle) {
    let calls = app.state::<Calls>();
    let mut state = calls.0.lock().unwrap();
    // Joining again: the mic dropping now isn't from leaving.
    state.left = None;
    if let Some(call) = state.call.as_mut().filter(|c| is_its_join_screen(c)) {
        call.join_screen = true;
        return;
    }
    let old = state.call.as_ref().map(|c| c.id);
    let n = new_call(&mut state, true);
    drop(state);
    if let Some(old) = old {
        notify::remove(&prompt_id(old));
    }
    eprintln!("minutely: Teams opened another Join screen: call {n}");
    let app = app.clone();
    thread::spawn(move || call_started(&app, n));
}

fn new_call(state: &mut State, join_screen: bool) -> u64 {
    state.calls += 1;
    let id = state.calls;
    state.call = Some(Call { id, began: Instant::now(), join_screen, preset: None, started: false });
    id
}

/// Whether a recording that has been going for this long is of the call Teams
/// just took the mic for.
fn is_of_call(recorded_for: Duration) -> bool {
    recorded_for <= JOIN_WITHIN
}

/// Whether the recording stops now, some time after Teams let go of the
/// mic at `since`: not if Teams took it again meanwhile.
fn ends_with_call(state: &State, since: Instant) -> bool {
    state.watching && !state.mic && state.off_since == Some(since) && state.recording.is_some_and(|r| r.on_call)
}

fn mic_changed(app: &AppHandle, on: bool) {
    let calls = app.state::<Calls>();
    let mut state = calls.0.lock().unwrap();
    if on == state.mic {
        return;
    }
    state.mic = on;
    if !on {
        eprintln!("minutely: Teams let go of the mic");
        let since = Instant::now();
        state.off_since = Some(since);
        end_after(app, since, if has_left(&state) { LEFT_FOR } else { CALL_OVER });
        return;
    }
    if let Some(r) = state.recording.as_mut().filter(|r| !r.on_call && is_of_call(r.started.elapsed())) {
        r.on_call = true;
    }
    let new = is_new_call(state.call.is_some(), state.off_since.map(|t| t.elapsed()));
    state.off_since = None;
    if !new {
        eprintln!("minutely: Teams took the mic again, same call");
        return;
    }
    let n = new_call(&mut state, false);
    drop(state);
    eprintln!("minutely: Teams took the mic: call {n}");
    let app = app.clone();
    thread::spawn(move || call_started(&app, n));
}

/// Whether you left the call: Teams' Leave button and the mic went together.
fn has_left(state: &State) -> bool {
    match (state.left, state.off_since) {
        (Some(left), Some(off)) if !state.mic => left.max(off) - left.min(off) < LEFT_WITHIN,
        _ => false,
    }
}

/// Teams' Leave button came or went.
fn in_call_changed(app: &AppHandle, on: bool) {
    let calls = app.state::<Calls>();
    let mut state = calls.0.lock().unwrap();
    state.left = (!on).then(Instant::now);
    // Gone after the mic: no need to wait out the rest of `CALL_OVER`.
    if let Some(since) = state.off_since.filter(|_| has_left(&state)) {
        end_after(app, since, LEFT_FOR);
    }
}

/// Ends the call, and its recording, unless Teams takes the mic again within `wait`.
fn end_after(app: &AppHandle, since: Instant, wait: Duration) {
    let app = app.clone();
    thread::spawn(move || {
        thread::sleep(wait);
        stop_with_call(&app, since);
        call_over(&app, since);
    });
}

/// "Stop when the call ends": Teams has been without the mic since `since`.
fn stop_with_call(app: &AppHandle, since: Instant) {
    if !app.state::<Prefs>().get().stop_with_call {
        return;
    }
    if !ends_with_call(&app.state::<Calls>().0.lock().unwrap(), since) {
        return;
    }
    eprintln!("minutely: Teams has been off the mic for {}s: stopping the recording", since.elapsed().as_secs());
    recorder::stop_after_call(app);
}

/// Teams has been without the mic since `since`: the call is over, and so is its prompt.
fn call_over(app: &AppHandle, since: Instant) {
    let calls = app.state::<Calls>();
    let mut state = calls.0.lock().unwrap();
    if state.mic || state.off_since != Some(since) {
        return;
    }
    if let Some(call) = state.call.take() {
        eprintln!("minutely: call {} is over", call.id);
        notify::remove(&prompt_id(call.id));
    }
}

/// A new call: works out which meeting it is, then asks or starts.
fn call_started(app: &AppHandle, n: u64) {
    let prefs = app.state::<Prefs>().get();
    let calendar = calendar_on_after_checks(app, Duration::from_secs(15));
    let automatic = prefs.start_automatically && calendar;
    if app.state::<Recorder>().phase() != Phase::Idle {
        eprintln!("minutely: call {n}: already recording");
        mark_started(app, n);
        return;
    }
    if !prefs.ask_to_record && !automatic {
        return;
    }
    let now = unix_now();
    let mut events = if calendar { todays_events(app, now) } else { None };
    let mut pick = events.as_deref().and_then(|e| meeting_on(e, now));
    // A meeting is on, but a call with no Join screen is one you placed or answered.
    let direct = pick.is_some() && through_join_screen(app, n) == Some(false);
    if direct {
        eprintln!("minutely: call {n}: no Join screen, so not the meeting on now");
        pick = None;
    }
    // A lookup takes 15-30 seconds, so ask first. Only starting by itself has to wait for it.
    let asked = pick.is_none() && !automatic;
    if asked {
        ask(app, n, "You're on a Teams call", "Record it?");
    }
    if calendar && pick.is_none() && !direct {
        eprintln!("minutely: call {n}: no Teams meeting on in the list, looking again");
        sync(app, Some(FRESH_LOOKUP_SECONDS));
        events = todays_events(app, now);
        pick = events.as_deref().and_then(|e| meeting_on(e, now));
        if pick.is_some() && through_join_screen(app, n) == Some(false) {
            eprintln!("minutely: call {n}: no Join screen, so not the meeting on now");
            pick = None;
        }
    }
    let preset = events.as_deref().map(|e| preset(e, pick, now));
    let title = pick.and_then(|i| events.as_ref()?[i]["title"].as_str().map(str::to_string));
    eprintln!("minutely: call {n}: {}", if title.is_some() { "a calendar meeting" } else { "not on the calendar" });
    {
        let calls = app.state::<Calls>();
        let mut state = calls.0.lock().unwrap();
        match state.call.as_mut() {
            Some(call) if call.id == n && !call.started => call.preset = preset.clone(),
            // Over, or recorded by hand, while looking.
            _ => return,
        }
    }
    if app.state::<Recorder>().phase() != Phase::Idle {
        mark_started(app, n);
        return;
    }
    if asked {
        return;
    }
    match title {
        Some(title) if automatic => {
            mark_started(app, n);
            match recorder::start_with(app, preset, true) {
                Ok(()) => {
                    notify::post_with(
                        &recording_id(n),
                        &format!("Recording {title}"),
                        "Let everyone know you're recording.",
                        Some(Buttons::Stop),
                    );
                }
                Err(message) => recorder::show_error(app, "Couldn't record", &message),
            }
        }
        Some(title) if prefs.ask_to_record => ask(app, n, &format!("{title} has started"), "Record it?"),
        None if prefs.ask_to_record => ask(app, n, "You're on a Teams call", "Record it?"),
        _ => {}
    }
}

/// The prompt: a notification whose click or Record button starts recording.
/// Without notifications (`tauri dev`), an alert above every other window: the
/// app's own dialogs can open behind Teams.
fn ask(app: &AppHandle, n: u64, title: &str, body: &str) {
    if notify::post_with(&prompt_id(n), title, body, Some(Buttons::Record)) {
        return;
    }
    let (app, title, body) = (app.clone(), title.to_string(), body.to_string());
    thread::spawn(move || {
        let waiting = || {
            let calls = app.state::<Calls>();
            let state = calls.0.lock().unwrap();
            state.call.as_ref().is_some_and(|c| c.id == n && !c.started)
        };
        if notify::alert(&title, &body, "Record", "Not now", waiting) {
            record_call(&app, n);
        }
    });
}

fn mark_started(app: &AppHandle, n: u64) {
    if let Some(call) = app.state::<Calls>().0.lock().unwrap().call.as_mut().filter(|c| c.id == n) {
        call.started = true;
    }
}

/// Record, from the prompt.
fn record_call(app: &AppHandle, n: u64) {
    notify::remove(&prompt_id(n));
    let preset = {
        let calls = app.state::<Calls>();
        let mut state = calls.0.lock().unwrap();
        match state.call.as_mut() {
            Some(call) if call.id == n && !call.started => {
                call.started = true;
                call.preset.clone()
            }
            _ => {
                eprintln!("minutely: Record clicked for call {n}, which is over or already recorded");
                return;
            }
        }
    };
    if app.state::<Recorder>().phase() != Phase::Idle {
        return;
    }
    if let Err(message) = recorder::start_with(app, preset, false) {
        recorder::show_error(app, "Couldn't record", &message);
    }
}

/// A notification was clicked: the prompt records, "Recording…" opens the scratchpad.
pub fn clicked(app: &AppHandle, id: &str) {
    if let Some(n) = id.strip_prefix("call:").and_then(|n| n.parse().ok()) {
        record_call(app, n);
    } else if id.starts_with("recording:") {
        let _ = crate::scratchpad::show(app);
    }
}

/// A notification's button.
pub fn button(app: &AppHandle, id: &str, action: &str) {
    match action {
        "record" => clicked(app, id),
        "stop" => recorder::stop(app),
        _ => {}
    }
}

/// For a recording started by hand: the call under way's event.json, once it's been
/// worked out, so the recorder doesn't pick a meeting by its time alone.
pub fn preset_for_call(app: &AppHandle) -> Option<Value> {
    let calls = app.state::<Calls>();
    let state = calls.0.lock().unwrap();
    state.call.as_ref().filter(|c| state.mic && !c.started).and_then(|c| c.preset.clone())
}

/// A recording started, from here or by hand: the call needs no prompt.
pub fn recording_started(app: &AppHandle) {
    let id = {
        let calls = app.state::<Calls>();
        let mut state = calls.0.lock().unwrap();
        let id = state.call.as_mut().map(|call| {
            call.started = true;
            call.id
        });
        state.recording = Some(Recording { started: Instant::now(), on_call: state.mic, call: id });
        id
    };
    if let Some(n) = id {
        notify::remove(&prompt_id(n));
    }
}

/// The recording ended: its "Recording…" notification and Stop button go.
/// `mistake`: it had started on its own and was stopped at once.
pub fn recording_ended(app: &AppHandle, mistake: bool) {
    let id = end_recording(&mut app.state::<Calls>().0.lock().unwrap(), mistake);
    if let Some(n) = id {
        notify::remove(&recording_id(n));
    }
}

/// Forgets the recording, and says which call it was started in. Stopped after
/// leaving, that call is done with, so joining again asks again however soon. Not
/// after a mistake: it would start on its own again once joining is through.
fn end_recording(state: &mut State, mistake: bool) -> Option<u64> {
    if !state.mic && !mistake {
        state.call = None;
    }
    state.recording.take().and_then(|r| r.call)
}

// MARK: picking (plain functions, tested)

/// Why an event can't be the meeting being joined.
fn skip_reason(e: &Value) -> Option<&'static str> {
    if e["cancelled"].as_bool() == Some(true) {
        Some("cancelled")
    } else if e["declined"].as_bool() == Some(true) {
        Some("declined")
    } else if e["all_day"].as_bool() == Some(true) {
        Some("all day")
    } else {
        None
    }
}

fn span(e: &Value) -> Option<(i64, i64)> {
    Some((unix(e["start"].as_str()?)?, unix(e["end"].as_str()?)?))
}

/// The Teams meeting on at `now` (from 5 minutes before its start until its end),
/// the one starting closest to `now` if there are several.
fn meeting_on(events: &[Value], now: i64) -> Option<usize> {
    events
        .iter()
        .enumerate()
        .filter(|(_, e)| skip_reason(e).is_none() && e["teams"].as_bool() == Some(true))
        .filter_map(|(i, e)| span(e).map(|(start, end)| (i, start, end)))
        .filter(|&(_, start, end)| start - EARLY <= now && now < end && end - start < LONGEST)
        .min_by_key(|&(i, start, _)| ((start - now).abs(), i))
        .map(|(i, _, _)| i)
}

/// event.json for a recording started from the prompt: `pick` (or none), and for
/// the scratchpad's Change, it and the other events within an hour, closest first.
/// The recorder sets `at` to when it started.
fn preset(events: &[Value], pick: Option<usize>, now: i64) -> Value {
    let mut near: Vec<(i64, usize)> = events
        .iter()
        .enumerate()
        .filter(|&(i, e)| Some(i) != pick && skip_reason(e).is_none())
        .filter_map(|(i, e)| span(e).map(|(start, end)| (i, start, end)))
        .filter(|&(_, start, end)| start <= now + 3600 && end >= now - 3600)
        .map(|(i, start, _)| ((start - now).abs(), i))
        .collect();
    near.sort();
    let choices: Vec<Value> = pick.into_iter().chain(near.into_iter().map(|(_, i)| i)).map(|i| events[i].clone()).collect();
    let event = pick.map(|i| events[i].clone());
    json!({
        "version": 1,
        "at": "",
        "picked_by": if event.is_some() { json!("calendar") } else { Value::Null },
        "event": event.unwrap_or(Value::Null),
        "ambiguous": false,
        "choices": choices,
    })
}

// MARK: times

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// "2026-12-16T09:30:00+11:00" (or with Z, or fractional seconds) as seconds since 1970.
fn unix(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let mut rest = &s[19..];
    if let Some(r) = rest.strip_prefix('.') {
        rest = r.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest {
        "Z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let digits: String = rest[1..].chars().filter(|c| *c != ':').collect();
            if digits.len() != 4 {
                return None;
            }
            sign * (digits[..2].parse::<i64>().ok()? * 3600 + digits[2..].parse::<i64>().ok()? * 60)
        }
    };
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + se - offset)
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn local(t: i64) -> libc::tm {
    let time = t as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&time, &mut tm) };
    tm
}

/// The local date, yyyy-MM-dd.
fn today(t: i64) -> String {
    let tm = local(t);
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

/// The local time, "9:05 am".
fn clock(t: i64) -> String {
    let tm = local(t);
    let h = match tm.tm_hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{:02} {}", tm.tm_min, if tm.tm_hour < 12 { "am" } else { "pm" })
}

// MARK: the Meetings submenu

/// Rebuilds the Meetings submenu from what's held now. Called from any thread.
pub fn refresh_menu(app: &AppHandle) {
    let calendar = calendar_on(app);
    let connected = app.state::<Prefs>().calendar_connected();
    let day = app.state::<Calls>().0.lock().unwrap().day.clone();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let submenu = handle.state::<crate::TrayItems>().meetings.clone();
        if let Err(e) = fill(&handle, &submenu, calendar, connected, &day) {
            eprintln!("minutely: can't update the Meetings menu: {e}");
        }
    });
}

fn fill(app: &AppHandle, submenu: &Submenu<Wry>, calendar: bool, connected: Option<bool>, day: &Day) -> tauri::Result<()> {
    while submenu.remove_at(0)?.is_some() {}
    let note = |text: &str| MenuItem::new(app, text, false, None::<&str>);
    if !calendar {
        let why = if connected == Some(false) { "Microsoft 365 isn't connected in Claude" } else { "The calendar is off" };
        submenu.append(&note(why)?)?;
        submenu.append(&MenuItem::with_id(app, "calendar-settings", "Settings…", true, None::<&str>)?)?;
        return Ok(());
    }
    let today = today(unix_now());
    let current = day.date == today && day.synced.is_some();
    if !current {
        submenu.append(&note(if day.looking { "Looking at your calendar…" } else { "No events yet" })?)?;
    } else if day.events.is_empty() {
        submenu.append(&note("Nothing on today")?)?;
    }
    if current {
        for e in &day.events {
            submenu.append(&event_item(app, e)?)?;
        }
    }
    submenu.append(&PredefinedMenuItem::separator(app)?)?;
    let status = match (&day.synced, &day.error) {
        _ if day.looking => "Syncing…".to_string(),
        (_, Some(error)) => format!("Sync failed: {}", short(error, 60)),
        (Some(at), None) if current => format!("Synced {at}"),
        _ => "Not synced yet".to_string(),
    };
    submenu.append(&note(&status)?)?;
    submenu.append(&MenuItem::with_id(app, "sync-calendar", "Sync calendar", !day.looking, None::<&str>)?)?;
    Ok(())
}

/// One event: "9:30 am  Title · Teams · 4 people", with its people in a submenu.
/// Ones that can't prompt are greyed, with the reason.
fn event_item(app: &AppHandle, e: &Value) -> tauri::Result<Submenu<Wry>> {
    let time = e["start"].as_str().and_then(unix).map(clock).unwrap_or_default();
    let title = short(e["title"].as_str().unwrap_or("(no title)"), 50);
    let people: Vec<String> = e["attendees"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| p["name"].as_str()).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    let count = e["attendees"].as_array().map_or(0, Vec::len);
    let mut text = format!("{time}  {title}");
    if let Some(reason) = skip_reason(e) {
        text += &format!("  ({reason})");
    } else {
        if e["teams"].as_bool() == Some(true) {
            text += " · Teams";
        }
        match count {
            0 => {}
            1 => text += " · 1 person",
            n => text += &format!(" · {n} people"),
        }
    }
    let organizer = e["organizer"]["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let mut items: Vec<MenuItem<Wry>> = Vec::new();
    if let Some(name) = &organizer {
        items.push(MenuItem::new(app, format!("Organizer: {name}"), false, None::<&str>)?);
    }
    const SHOWN: usize = 30;
    let others: Vec<&String> = people.iter().filter(|n| Some(*n) != organizer.as_ref()).collect();
    for name in others.iter().take(SHOWN) {
        items.push(MenuItem::new(app, name.as_str(), false, None::<&str>)?);
    }
    if others.len() > SHOWN {
        items.push(MenuItem::new(app, format!("+{} more", others.len() - SHOWN), false, None::<&str>)?);
    }
    if count > people.len() {
        let n = count - people.len();
        items.push(MenuItem::new(app, format!("{n} without a name"), false, None::<&str>)?);
    }
    if items.is_empty() {
        items.push(MenuItem::new(app, "No one else invited", false, None::<&str>)?);
    }
    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect();
    Submenu::with_items(app, text, skip_reason(e).is_none(), &refs)
}

fn short(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { s.chars().take(max - 1).collect::<String>() + "…" }
}

/// The Meetings submenu's own items.
pub fn menu_event(app: &AppHandle, id: &str) -> bool {
    match id {
        "sync-calendar" => sync_clicked(app),
        "calendar-settings" => {
            let _ = crate::settings::open_settings(app);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, start: &str, end: &str, teams: bool) -> Value {
        json!({"title": title, "start": start, "end": end, "teams": teams, "all_day": false,
               "cancelled": false, "declined": false, "organizer": null, "attendees": []})
    }

    fn at(s: &str) -> i64 {
        unix(s).unwrap()
    }

    #[test]
    fn reads_times_with_an_offset() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2026-12-16T09:30:00+11:00"), unix("2026-12-15T22:30:00Z"));
        assert_eq!(unix("2026-12-16T09:30:00.0000000-0500"), unix("2026-12-16T14:30:00Z"));
        assert_eq!(unix("2024-02-29T00:00:00Z"), Some(1709164800));
        assert_eq!(unix("2026-12-16 09:30"), None);
        assert_eq!(unix("2026-12-16T09:30:00+11"), None);
    }

    #[test]
    fn a_teams_meeting_is_on_from_five_minutes_before_until_it_ends() {
        let events = vec![event("Standup", "2026-12-16T09:30:00+11:00", "2026-12-16T09:45:00+11:00", true)];
        assert_eq!(meeting_on(&events, at("2026-12-16T09:24:00+11:00")), None);
        assert_eq!(meeting_on(&events, at("2026-12-16T09:25:00+11:00")), Some(0));
        assert_eq!(meeting_on(&events, at("2026-12-16T09:44:59+11:00")), Some(0));
        assert_eq!(meeting_on(&events, at("2026-12-16T09:45:00+11:00")), None);
    }

    #[test]
    fn only_teams_meetings_that_can_be_on_count() {
        let mut declined = event("Declined", "2026-12-16T10:00:00+11:00", "2026-12-16T11:00:00+11:00", true);
        declined["declined"] = json!(true);
        let mut all_day = event("Leave", "2026-12-16T00:00:00+11:00", "2026-12-17T00:00:00+11:00", true);
        all_day["all_day"] = json!(true);
        let in_person = event("In the room", "2026-12-16T10:00:00+11:00", "2026-12-16T11:00:00+11:00", false);
        let events = vec![declined, all_day, in_person];
        assert_eq!(meeting_on(&events, at("2026-12-16T10:05:00+11:00")), None);
    }

    #[test]
    fn a_day_long_event_is_never_on() {
        // 00:00 to 23:59 with a Teams link, not marked all day.
        let events = vec![
            event("Block", "2026-12-16T00:00:00+11:00", "2026-12-16T23:59:00+11:00", true),
            event("Earlier", "2026-12-16T11:30:00+11:00", "2026-12-16T12:00:00+11:00", true),
        ];
        assert_eq!(meeting_on(&events, at("2026-12-16T12:23:00+11:00")), None);
        // But it's still offered in Change.
        let doc = preset(&events, None, at("2026-12-16T12:23:00+11:00"));
        assert_eq!(doc["choices"].as_array().map(Vec::len), Some(2));
        // Just under 12 hours is a meeting.
        let workshop = vec![event("Workshop", "2026-12-16T08:00:00+11:00", "2026-12-16T19:59:00+11:00", true)];
        assert_eq!(meeting_on(&workshop, at("2026-12-16T12:00:00+11:00")), Some(0));
    }

    #[test]
    fn of_two_on_the_closest_start_wins() {
        let events = vec![
            event("Long one", "2026-12-16T09:00:00+11:00", "2026-12-16T11:00:00+11:00", true),
            event("Next one", "2026-12-16T10:00:00+11:00", "2026-12-16T10:30:00+11:00", true),
        ];
        assert_eq!(meeting_on(&events, at("2026-12-16T09:58:00+11:00")), Some(1));
        assert_eq!(meeting_on(&events, at("2026-12-16T09:20:00+11:00")), Some(0));
    }

    #[test]
    fn the_preset_has_the_pick_first_then_events_near_by() {
        let mut cancelled = event("Cancelled", "2026-12-16T10:00:00+11:00", "2026-12-16T10:30:00+11:00", true);
        cancelled["cancelled"] = json!(true);
        let events = vec![
            event("Early", "2026-12-16T08:00:00+11:00", "2026-12-16T08:30:00+11:00", true),
            event("Later", "2026-12-16T10:30:00+11:00", "2026-12-16T11:00:00+11:00", false),
            event("This one", "2026-12-16T10:00:00+11:00", "2026-12-16T10:30:00+11:00", true),
            cancelled,
        ];
        let now = at("2026-12-16T10:01:00+11:00");
        let doc = preset(&events, meeting_on(&events, now), now);
        assert_eq!(doc["event"]["title"], "This one");
        assert_eq!(doc["picked_by"], "calendar");
        let titles: Vec<&str> = doc["choices"].as_array().unwrap().iter().map(|c| c["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["This one", "Later"]);

        let none = preset(&events, None, now);
        assert!(none["event"].is_null() && none["picked_by"].is_null());
        assert_eq!(none["choices"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_recording_of_a_call_ends_with_it() {
        let since = Instant::now();
        let left = |on_call| State {
            watching: true,
            off_since: Some(since),
            recording: Some(Recording { started: since, on_call, call: None }),
            ..State::default()
        };
        assert!(ends_with_call(&left(true), since));
        // In person, or started after the call.
        assert!(!ends_with_call(&left(false), since));
        assert!(!ends_with_call(&State { recording: None, ..left(true) }, since));
        // Joined again, and joined again then left again (that has its own wait).
        assert!(!ends_with_call(&State { mic: true, off_since: None, ..left(true) }, since));
        assert!(!ends_with_call(&State { off_since: Some(since + Duration::from_secs(20)), ..left(true) }, since));
        // The watcher ended, so whether Teams has the mic isn't known.
        assert!(!ends_with_call(&State { watching: false, ..left(true) }, since));
    }

    #[test]
    fn a_recording_started_just_before_joining_is_of_the_call() {
        assert!(is_of_call(Duration::from_secs(90)));
        assert!(!is_of_call(Duration::from_secs(11 * 60)));
    }

    #[test]
    fn a_short_drop_is_the_same_call() {
        assert!(is_new_call(false, None));
        assert!(is_new_call(false, Some(Duration::from_secs(5))));
        assert!(!is_new_call(true, Some(Duration::from_secs(16))));
        assert!(is_new_call(true, Some(Duration::from_secs(31))));
    }

    #[test]
    fn leaving_is_the_button_and_the_mic_going_together() {
        let now = Instant::now();
        let state = |mic, left: Option<u64>, off: Option<u64>| State {
            mic,
            left: left.map(|s| now + Duration::from_secs(s)),
            off_since: off.map(|s| now + Duration::from_secs(s)),
            ..State::default()
        };
        assert!(has_left(&state(false, Some(0), Some(1))));
        assert!(has_left(&state(false, Some(1), Some(0))));
        // Joining or a device change: no button yet, or it's still there.
        assert!(!has_left(&state(false, None, Some(1))));
        // The button can't be seen (a small window, say), but the call goes on.
        assert!(!has_left(&state(true, Some(0), None)));
        assert!(!has_left(&state(false, Some(0), Some(60))));
    }

    #[test]
    fn a_second_join_screen_is_another_call() {
        let mut state = State::default();
        assert_eq!(new_call(&mut state, false), 1);
        assert!(is_its_join_screen(state.call.as_ref().unwrap()));
        // Cancelled and opened again, with the mic held all along.
        state.call.as_mut().unwrap().join_screen = true;
        assert!(!is_its_join_screen(state.call.as_ref().unwrap()));
        // Found by the mic alone, a while ago.
        let call = state.call.as_mut().unwrap();
        call.join_screen = false;
        call.began = Instant::now() - Duration::from_secs(60);
        assert!(!is_its_join_screen(call));
        assert_eq!(new_call(&mut state, true), 2);
    }

    #[test]
    fn joining_again_after_stopping_is_a_new_call() {
        let recorded = |mic| State {
            mic,
            call: Some(Call { id: 7, began: Instant::now(), join_screen: true, preset: None, started: true }),
            recording: Some(Recording { started: Instant::now(), on_call: true, call: Some(7) }),
            ..State::default()
        };
        // Left, pressed Stop, and joined again 8 seconds later.
        let mut left = recorded(false);
        assert_eq!(end_recording(&mut left, false), Some(7));
        assert!(left.recording.is_none());
        assert!(is_new_call(left.call.is_some(), Some(Duration::from_secs(28))));
        // Stopped while still on the call: don't ask again in it.
        let mut still_on = recorded(true);
        end_recording(&mut still_on, false);
        assert!(!is_new_call(still_on.call.is_some(), Some(Duration::from_secs(5))));
        // Started on its own and stopped at once, while joining.
        let mut mistaken = recorded(false);
        end_recording(&mut mistaken, true);
        assert!(!is_new_call(mistaken.call.is_some(), Some(Duration::from_secs(16))));
    }
}
