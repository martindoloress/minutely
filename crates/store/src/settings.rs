//! `settings.json` in Application Support: the settings the app's Settings
//! window edits. The `notes` CLI reads the same file, so the terminal and the
//! app agree. An environment variable (`MINUTELY_NOTES_DIR`,
//! `MINUTELY_USER_NAME`) still wins over the file, and a missing or partial file
//! falls back to the defaults. There are no secrets in it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::data_dir;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Where meeting files go. None: `~/Documents/Meeting Notes`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes_folder: Option<PathBuf>,
    /// Your name in the notes, in place of "Me". None: the macOS account's first name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    /// The template new notes are written with.
    pub template: String,
    /// The Claude model new notes are written with (`claude -p --model`).
    pub model: String,
    /// Starts or stops recording from any app, in the global-shortcut plugin's format.
    pub hotkey: String,
    /// Days to keep a session's audio; 0 keeps it for ever. Step 9 uses it.
    pub keep_audio_days: u32,
    /// "Use my calendar": recordings look up their calendar event through Claude's
    /// Microsoft 365 connector. None: on when the connector is connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_calendar: Option<bool>,
    /// "Ask to record when I join a Teams call": a notification with Record.
    pub ask_to_record: bool,
    /// "Start automatically": a Teams meeting on the calendar starts recording
    /// when you join, instead of asking. Off by default: it records before you've told anyone.
    pub start_automatically: bool,
    /// "Stop when the call ends": a recording of a Teams call stops a minute
    /// after Teams lets go of the mic.
    pub stop_with_call: bool,
    /// "Tell speakers apart": the other side of a call is sorted into voices.
    pub diarize: bool,
    /// "Read names from Teams": who's speaking is read from Teams' window while
    /// recording. Does nothing until macOS's Accessibility permission is given.
    pub teams_names: bool,
    /// Dictation (milestone 7): hold `dictation_hotkey`, speak, and the text is
    /// pasted at the cursor. Off by default: its hotkey is taken from every app.
    pub dictation: bool,
    /// Held to dictate, in the global-shortcut plugin's format.
    pub dictation_hotkey: String,
    /// Names and terms whisper should spell right.
    pub dictation_vocabulary: Vec<String>,
    /// Claude tidies what you said before it's pasted (`claude -p`; slower).
    pub dictation_polish: bool,
    /// "Show words as you speak": the pill shows what whisper has heard so far.
    pub dictation_caption: bool,
    /// The windows' look: "system" (follow the Mac), "light" or "dark".
    pub appearance: String,
}

pub const APPEARANCES: [&str; 3] = ["system", "light", "dark"];

pub const MODELS: [&str; 3] = ["sonnet", "opus", "haiku"];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            notes_folder: None,
            user_name: None,
            template: "default".into(),
            model: "sonnet".into(),
            hotkey: "CmdOrCtrl+Shift+R".into(),
            keep_audio_days: 7,
            use_calendar: None,
            ask_to_record: true,
            start_automatically: false,
            stop_with_call: true,
            diarize: true,
            teams_names: true,
            dictation: false,
            dictation_hotkey: "Alt+Space".into(),
            dictation_vocabulary: Vec::new(),
            dictation_polish: false,
            dictation_caption: true,
            appearance: "system".into(),
        }
    }
}

/// `~/Library/Application Support/Minutely/settings.json`.
pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

/// `~/Documents/Meeting Notes`.
pub fn default_notes_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Documents").join("Meeting Notes")
}

impl Settings {
    /// The saved settings, or the defaults if there's no file or it can't be read.
    pub fn load() -> Settings {
        Self::load_from(&settings_path()).unwrap_or_default()
    }

    /// None when the file is missing or unreadable (a bad file is reported, not fatal).
    pub fn load_from(path: &Path) -> Option<Settings> {
        let text = std::fs::read_to_string(path).ok()?;
        match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => Some(settings.tidied()),
            Err(e) => {
                eprintln!("minutely: ignoring {}: {e}", path.display());
                None
            }
        }
    }

    pub fn exists() -> bool {
        settings_path().is_file()
    }

    /// Writes the file whole, through a temporary file so a crash never leaves half of it.
    pub fn save(&self) -> Result<(), String> {
        self.save_to(&settings_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let tidied = self.clone().tidied();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
        }
        let json = serde_json::to_string_pretty(&tidied).map_err(|e| e.to_string())? + "\n";
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("can't write {}: {e}", path.display()))
    }

    /// Blank values mean "the default", so they're stored as absent.
    fn tidied(mut self) -> Settings {
        let defaults = Settings::default();
        self.user_name = self.user_name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        self.notes_folder = self.notes_folder.filter(|p| !p.as_os_str().is_empty());
        let mut seen = std::collections::HashSet::new();
        self.dictation_vocabulary = self.dictation_vocabulary.iter().map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty() && seen.insert(w.to_lowercase())).collect();
        if !APPEARANCES.contains(&self.appearance.as_str()) {
            self.appearance = defaults.appearance.clone();
        }
        for (value, default) in [(&mut self.template, defaults.template), (&mut self.model, defaults.model), (&mut self.hotkey, defaults.hotkey), (&mut self.dictation_hotkey, defaults.dictation_hotkey)] {
            if value.trim().is_empty() {
                *value = default;
            } else {
                *value = value.trim().to_string();
            }
        }
        self
    }

    /// The notes folder in use: MINUTELY_NOTES_DIR, else this setting, else the default.
    pub fn notes_folder_in_use(&self) -> PathBuf {
        match std::env::var_os("MINUTELY_NOTES_DIR") {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => self.notes_folder.clone().unwrap_or_else(default_notes_folder),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_partial_files_use_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load_from(&path), None);

        std::fs::write(&path, r#"{"model": "opus", "somethingNew": 1}"#).unwrap();
        let settings = Settings::load_from(&path).unwrap();
        assert_eq!(settings.model, "opus");
        assert_eq!(settings.template, "default");
        assert_eq!(settings.keep_audio_days, 7);
        assert_eq!(settings.notes_folder, None);
        assert_eq!(settings.use_calendar, None);
        assert!(settings.ask_to_record);
        assert!(!settings.start_automatically);
        assert!(settings.stop_with_call);
        assert!(settings.diarize);
        assert!(settings.teams_names);

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load_from(&path), None);
    }

    #[test]
    fn saving_round_trips_and_drops_blanks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.json");
        let settings = Settings {
            notes_folder: Some("/tmp/Notes".into()),
            user_name: Some("  ".into()),
            template: " brief ".into(),
            model: "".into(),
            hotkey: "CmdOrCtrl+Alt+M".into(),
            keep_audio_days: 0,
            use_calendar: Some(false),
            ask_to_record: false,
            start_automatically: true,
            stop_with_call: false,
            diarize: false,
            teams_names: false,
            dictation: true,
            dictation_hotkey: " ".into(),
            dictation_vocabulary: vec![" Altus ".into(), "".into(), "altus".into(), "Priya Shah".into()],
            dictation_polish: true,
            dictation_caption: false,
            appearance: "sepia".into(),
        };
        settings.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("userName"), "{text}");
        let loaded = Settings::load_from(&path).unwrap();
        assert_eq!(loaded.user_name, None);
        assert_eq!(loaded.template, "brief");
        assert_eq!(loaded.model, "sonnet");
        assert_eq!(loaded.keep_audio_days, 0);
        assert_eq!(loaded.use_calendar, Some(false));
        assert!(!loaded.ask_to_record);
        assert!(loaded.start_automatically);
        assert!(!loaded.stop_with_call);
        assert!(!loaded.diarize);
        assert!(!loaded.teams_names);
        assert!(loaded.dictation);
        assert_eq!(loaded.dictation_hotkey, "Alt+Space");
        assert_eq!(loaded.dictation_vocabulary, vec!["Altus", "Priya Shah"]);
        assert!(loaded.dictation_polish);
        assert!(!loaded.dictation_caption);
        assert_eq!(loaded.appearance, "system");
        assert_eq!(loaded.notes_folder.as_deref(), Some(Path::new("/tmp/Notes")));
    }
}
