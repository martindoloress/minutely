//! The tray's "Recent notes" submenu: the newest meeting files in the notes
//! folder, so missing a notification doesn't lose the meeting. Step 6's notes
//! window takes over from this.

use std::path::{Path, PathBuf};

use tauri::menu::{MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Wry};

const SHOWN: usize = 5;

/// The CLI's notes folder: MINUTELY_NOTES_DIR, else ~/Documents/Meeting Notes.
pub fn notes_dir(app: &AppHandle) -> PathBuf {
    match std::env::var_os("MINUTELY_NOTES_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().document_dir().unwrap_or_default().join("Meeting Notes"),
    }
}

/// Meeting files are named `yyyy-MM-dd HHmm Title.md`, so the name sorts by date.
fn newest(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    files.sort();
    files.into_iter().rev().take(SHOWN).collect()
}

/// "Standup  ·  14 Dec 16:56" from "2026-12-14 1656 Standup".
fn label(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let parts: Vec<&str> = stem.splitn(3, ' ').collect();
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if let [date, time, title] = parts[..] {
        let d: Vec<&str> = date.split('-').collect();
        let month = d.get(1).and_then(|m| m.parse::<usize>().ok()).and_then(|m| MONTHS.get(m.wrapping_sub(1)));
        if let (Some(month), Some(day), 4) = (month, d.get(2), time.len()) {
            return format!("{title}  ·  {} {month} {}:{}", day.trim_start_matches('0'), &time[..2], &time[2..]);
        }
    }
    stem.into_owned()
}

/// Rebuilds the submenu from the folder. Call from any thread.
pub fn refresh(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(e) = rebuild(&handle) {
            eprintln!("minutely: can't list recent notes: {e}");
        }
    });
}

fn rebuild(app: &AppHandle) -> tauri::Result<()> {
    let submenu = &app.state::<crate::TrayItems>().recent;
    for item in submenu.items()? {
        submenu.remove(&item)?;
    }
    let files = newest(&notes_dir(app));
    if files.is_empty() {
        submenu.append(&MenuItem::with_id(app, "recent-none", "No notes yet", false, None::<&str>)?)?;
    }
    for file in files {
        let id = format!("recent:{}", file.display());
        submenu.append(&MenuItem::with_id(app, id, label(&file), true, None::<&str>)?)?;
    }
    submenu.append(&PredefinedMenuItem::separator(app)?)?;
    submenu.append(&MenuItem::with_id(app, "notes-folder", "Show all in Finder", true, None::<&str>)?)?;
    Ok(())
}

pub fn submenu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    Submenu::with_id(app, "recent", "Recent notes", true)
}
