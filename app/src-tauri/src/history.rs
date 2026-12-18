//! Dictation history (milestone 7, step 6): the last 20, newest first, in
//! `~/Library/Application Support/Minutely/dictations.json` so they survive a
//! restart. Text only. Since milestone 8 they're shown in their own window,
//! Dictations (`Dictations.tsx`), opened from the menu bar and from Settings,
//! with Copy for when a paste went to the wrong place.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) const LABEL: &str = "dictations";
/// Sent to every window when the list changes.
const CHANGED: &str = "dictations-changed";
pub(crate) const KEEP: usize = 20;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub text: String,
    /// When, in Unix seconds.
    pub at: u64,
}

pub struct History {
    entries: Mutex<Vec<Entry>>,
}

fn path() -> PathBuf {
    store::data_dir().join("dictations.json")
}

pub(crate) fn load_from(path: &Path) -> Vec<Entry> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub(crate) fn save_to(path: &Path, entries: &[Entry]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    file.write_all(serde_json::to_string_pretty(entries).unwrap_or_default().as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Newest first, at most `KEEP`.
pub(crate) fn added(mut entries: Vec<Entry>, entry: Entry) -> Vec<Entry> {
    entries.insert(0, entry);
    entries.truncate(KEEP);
    entries
}

pub(crate) fn init(app: &AppHandle) {
    app.manage(History { entries: Mutex::new(load_from(&path())) });
}

pub(crate) fn add(app: &AppHandle, text: &str) {
    let state = app.state::<History>();
    let mut entries = state.entries.lock().unwrap();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    *entries = added(std::mem::take(&mut *entries), Entry { text: text.to_string(), at });
    if let Err(e) = save_to(&path(), &entries) {
        eprintln!("minutely: dictation: can't save the history: {e}");
    }
    drop(entries);
    let _ = app.emit(CHANGED, ());
}

/// The Dictations window, from the menu bar or Settings.
pub(crate) fn open(app: &AppHandle) -> tauri::Result<()> {
    crate::show_window(app, LABEL, "Dictations", (620.0, 700.0))
}

#[tauri::command]
pub fn open_dictations(app: AppHandle) -> Result<(), String> {
    open(&app).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_dictations(app: AppHandle) -> Vec<Entry> {
    app.state::<History>().entries.lock().unwrap().clone()
}

#[tauri::command]
pub fn copy_dictation(text: String) {
    crate::paste::copy(&text);
}

/// Clear all: empties the list and deletes `dictations.json`.
#[tauri::command]
pub fn clear_dictations(app: AppHandle) {
    app.state::<History>().entries.lock().unwrap().clear();
    if let Err(e) = std::fs::remove_file(path()) {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("minutely: dictation: can't delete the history: {e}");
        }
    }
    let _ = app.emit(CHANGED, ());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Entry {
        Entry { text: text.into(), at: 1_797_000_000 }
    }

    #[test]
    fn newest_first_and_at_most_twenty() {
        let mut list = Vec::new();
        for i in 0..25 {
            list = added(list, entry(&format!("note {i}")));
        }
        assert_eq!(list.len(), KEEP);
        assert_eq!(list[0].text, "note 24");
        assert_eq!(list[KEEP - 1].text, "note 5");
    }

    #[test]
    fn survives_a_restart_and_only_you_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dictations.json");
        assert!(load_from(&path).is_empty());
        let list = added(added(Vec::new(), entry("first")), entry("second"));
        save_to(&path, &list).unwrap();
        assert_eq!(load_from(&path), list);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::write(&path, "not json").unwrap();
        assert!(load_from(&path).is_empty());
    }
}
