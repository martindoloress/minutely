//! Downloading the Whisper and voice detection models: `notes models --download
//! --events`, which fetches pinned files and checks their SHA-256. Progress goes
//! to the Setup and Settings windows as `model-download` events. Cancel closes
//! the sidecar's stdin, which makes it delete its partial file and stop (as it
//! does if the app quits mid-download).

use std::io::{BufRead, BufReader};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::thread;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::recorder::sidecar;

/// What the windows show.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    Idle,
    Running { name: String, bytes: u64, total: u64 },
    Failed { message: String },
    Done,
}

pub struct Download {
    status: Mutex<Status>,
    /// The running download's stdin; dropping it cancels.
    stdin: Mutex<Option<ChildStdin>>,
}

pub fn init(app: &AppHandle) {
    app.manage(Download { status: Mutex::new(Status::Idle), stdin: Mutex::new(None) });
}

/// One line of `notes models --download --events`.
#[derive(Deserialize, Debug)]
#[serde(tag = "event", rename_all = "kebab-case")]
enum Event {
    Start { name: String, total: u64 },
    Progress { name: String, bytes: u64, total: u64 },
    Done {},
    Error { message: String },
    Cancelled {},
}

fn set(app: &AppHandle, status: Status) {
    *app.state::<Download>().status.lock().unwrap() = status.clone();
    let _ = app.emit("model-download", status);
}

#[tauri::command]
pub fn model_download_status(app: AppHandle) -> Status {
    app.state::<Download>().status.lock().unwrap().clone()
}

/// Starts downloading whatever is missing, unless a download is already running.
#[tauri::command]
pub fn download_models(app: AppHandle) -> Result<(), String> {
    let state = app.state::<Download>();
    let mut stdin = state.stdin.lock().unwrap();
    if stdin.is_some() {
        return Ok(());
    }
    let mut child = Command::new(sidecar()?)
        .args(["models", "--download", "--events"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("can't run the notes sidecar: {e}"))?;
    *stdin = child.stdin.take();
    drop(stdin);
    let stdout = child.stdout.take().expect("piped stdout");
    set(&app, Status::Running { name: String::new(), bytes: 0, total: 0 });

    thread::spawn(move || {
        let mut failed = None;
        let mut cancelled = false;
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            match serde_json::from_str::<Event>(&line) {
                Ok(Event::Start { name, total }) => set(&app, Status::Running { name, bytes: 0, total }),
                Ok(Event::Progress { name, bytes, total }) => set(&app, Status::Running { name, bytes, total }),
                Ok(Event::Done {}) => {}
                Ok(Event::Error { message }) => failed = Some(message),
                Ok(Event::Cancelled {}) => cancelled = true,
                Err(_) => eprintln!("minutely: models: {line}"),
            }
        }
        let status = child.wait();
        *app.state::<Download>().stdin.lock().unwrap() = None;
        let end = match (failed, status) {
            (Some(message), _) => Status::Failed { message },
            _ if cancelled => Status::Idle,
            (None, Ok(s)) if s.success() => Status::Done,
            (None, Ok(s)) => Status::Failed { message: format!("The download stopped ({s}).") },
            (None, Err(e)) => Status::Failed { message: format!("The download stopped: {e}") },
        };
        eprintln!("minutely: model download: {end:?}");
        set(&app, end.clone());
        // The checks again, so the tray stops asking to finish setup; then the
        // meetings recorded without the models.
        if end == Status::Done {
            let _ = crate::settings::checks(&app, false);
            crate::jobs::retry_untranscribed(&app);
        }
    });
    Ok(())
}

/// Stops the download; the sidecar deletes its partial file.
#[tauri::command]
pub fn cancel_model_download(app: AppHandle) {
    app.state::<Download>().stdin.lock().unwrap().take();
}
