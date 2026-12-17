//! Recent dictations (milestone 7, step 6): the last 20, newest first, in
//! `~/Library/Application Support/Minutely/dictations.json` so they survive a
//! restart. Text only. The tray's Recent dictations submenu lists them, and
//! clicking one copies it, for when a paste went to the wrong place.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::{MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Wry};

pub(crate) const KEEP: usize = 20;
/// The menu shows this much of each.
const LABEL_CHARS: usize = 48;
pub(crate) const MENU_PREFIX: &str = "dictation-history:";
pub(crate) const CLEAR_ID: &str = "dictation-history-clear";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub text: String,
    /// When, in Unix seconds.
    pub at: u64,
}

pub struct History {
    entries: Mutex<Vec<Entry>>,
    menu: Submenu<Wry>,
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

/// One line, cut to fit a menu.
pub(crate) fn label(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= LABEL_CHARS {
        return line;
    }
    let cut: String = line.chars().take(LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Makes the submenu; `lib.rs` puts it in the tray menu.
pub(crate) fn init(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    let menu = Submenu::with_id(app, "dictation-history", "Recent dictations", false)?;
    app.manage(History { entries: Mutex::new(load_from(&path())), menu: menu.clone() });
    refresh(app);
    Ok(menu)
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
    refresh(app);
}

/// A click in the submenu.
pub(crate) fn menu_event(app: &AppHandle, id: &str) -> bool {
    let state = app.state::<History>();
    if id == CLEAR_ID {
        state.entries.lock().unwrap().clear();
        let _ = std::fs::remove_file(path());
        refresh(app);
        return true;
    }
    let Some(i) = id.strip_prefix(MENU_PREFIX).and_then(|i| i.parse::<usize>().ok()) else { return false };
    if let Some(entry) = state.entries.lock().unwrap().get(i) {
        crate::paste::copy(&entry.text);
    }
    true
}

/// Rebuilds the submenu, on the main thread (menu changes wait for it).
fn refresh(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<History>();
        let entries = state.entries.lock().unwrap().clone();
        let menu = &state.menu;
        if let Ok(items) = menu.items() {
            for item in items {
                let _ = menu.remove(&item);
            }
        }
        for (i, e) in entries.iter().enumerate() {
            if let Ok(item) = MenuItem::with_id(&handle, format!("{MENU_PREFIX}{i}"), label(&e.text), true, None::<&str>) {
                let _ = menu.append(&item);
            }
        }
        if !entries.is_empty() {
            if let Ok(sep) = PredefinedMenuItem::separator(&handle) {
                let _ = menu.append(&sep);
            }
            if let Ok(clear) = MenuItem::with_id(&handle, CLEAR_ID, "Clear", true, None::<&str>) {
                let _ = menu.append(&clear);
            }
        }
        let _ = menu.set_enabled(!entries.is_empty());
    });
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
    fn labels_are_one_short_line() {
        assert_eq!(label("Ship it\non  Friday"), "Ship it on Friday");
        let long = "word ".repeat(30);
        let l = label(&long);
        assert!(l.chars().count() <= LABEL_CHARS, "{l}");
        assert!(l.ends_with('…'));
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
