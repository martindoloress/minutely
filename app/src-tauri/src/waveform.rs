//! Waveforms for meetings transcribed before there were any (milestone 8). A new
//! meeting gets one from `notes transcribe`; an older one gets one here, from
//! `notes waveform`, while its audio is still there: when it's opened, and before
//! its audio is deleted, so no meeting loses the chance of one.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::AppHandle;

use crate::meetings::{busy, changed, store};
use crate::voices::notes;

/// Sessions tried since launch, so one that fails isn't tried every time it's opened.
static TRIED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Whether the session could have a waveform made: a transcript, audio, no waveform yet.
fn wanted(session: &Path) -> bool {
    !session.join(store::waveform::FILE).exists() && session.join("transcript.txt").is_file() && store::has_audio(session)
}

/// Makes the session's waveform if it's wanted, not being worked on, and not tried
/// before. Whether it made one. Blocks for a second or two.
pub fn ensure(app: &AppHandle, session: &Path) -> bool {
    if !wanted(session) || busy(app, session).is_some() {
        return false;
    }
    if !TRIED.lock().unwrap().get_or_insert_with(HashSet::new).insert(session.to_path_buf()) {
        return false;
    }
    match notes("waveform", session, None) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("minutely: no waveform for {}: {e}", session.display());
            false
        }
    }
}

/// The viewer opened a meeting with no waveform: make one if its audio is there.
/// The window reloads when it's ready.
#[tauri::command]
pub async fn make_waveform(app: AppHandle, id: String) -> Result<(), String> {
    let session = store().session(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        if ensure(&app, &session) {
            changed(&app);
        }
    })
    .await
    .map_err(|e| e.to_string())
}
