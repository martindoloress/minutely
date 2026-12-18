//! The Settings window and first-run setup.
//!
//! Settings live in `settings.json` (`store::Settings`), which the `notes`
//! sidecar reads too, so jobs pick up the notes folder, name, template and
//! model without being told. The app applies what only it uses: the hotkey, and
//! watching a new notes folder. Launch at login isn't in the file: macOS keeps
//! it (`SMAppService`), so the toggle shows what System Settings shows.
//!
//! Setup checks are `notes check --json`, which looks for things the same way
//! the jobs do. A failing check puts "Finish setup…" in the tray menu.

use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use store::settings::{default_notes_folder, MODELS};
use store::Settings;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::recorder::sidecar;

pub const SETUP: &str = "setup";
pub const SETTINGS: &str = "settings";

/// The settings in use, and whether a setup check is failing.
pub struct Prefs {
    current: Mutex<Settings>,
    setup_failing: Mutex<bool>,
    /// The last checks found a model missing.
    models_missing: Mutex<bool>,
    /// Whether the last checks found the Microsoft 365 connector connected. None before they've run.
    calendar_connected: Mutex<Option<bool>>,
}

impl Prefs {
    pub fn get(&self) -> Settings {
        self.current.lock().unwrap().clone()
    }

    pub fn setup_failing(&self) -> bool {
        *self.setup_failing.lock().unwrap()
    }

    pub fn models_missing(&self) -> bool {
        *self.models_missing.lock().unwrap()
    }

    /// Whether the last checks found the Microsoft 365 connector connected.
    pub fn calendar_connected(&self) -> Option<bool> {
        *self.calendar_connected.lock().unwrap()
    }
}

/// Loads the settings, before anything that reads them.
pub fn init(app: &AppHandle) {
    app.manage(Prefs {
        current: Mutex::new(Settings::load()),
        setup_failing: Mutex::new(false),
        models_missing: Mutex::new(false),
        calendar_connected: Mutex::new(None),
    });
    apply_appearance(app, &app.state::<Prefs>().get().appearance);
}

/// Light, dark or the Mac's own, for every window: the webviews' `prefers-color-scheme`
/// follows the app's appearance, so the stylesheet's dark tokens come with it.
fn apply_appearance(app: &AppHandle, appearance: &str) {
    app.set_theme(match appearance {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    });
}

/// Once the tray is up: on the first run (no settings.json yet) opens the setup
/// window; otherwise runs the checks quietly and flags a failure in the tray.
pub fn start(app: &AppHandle) {
    if !Settings::exists() {
        if let Err(e) = open_setup(app) {
            eprintln!("minutely: can't open the setup window: {e}");
        }
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = checks(&app, None) {
            eprintln!("minutely: setup checks: {e}");
        }
    });
}

pub fn open_setup(app: &AppHandle) -> tauri::Result<()> {
    crate::show_window(app, SETUP, "Welcome to Minutely", (560.0, 680.0))
}

pub fn open_settings(app: &AppHandle) -> tauri::Result<()> {
    crate::show_window(app, SETTINGS, "Minutely Settings", (580.0, 720.0))
}

/// Settings on its Setup tab. A window that's only being made now opens there by itself when a check is failing.
pub fn open_setup_tab(app: &AppHandle) -> tauri::Result<()> {
    open_settings(app)?;
    app.emit_to(SETTINGS, "settings-tab", "setup")
}

/// What the Settings window shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    settings: Settings,
    /// Shown as placeholders: what an empty field means.
    default_notes_folder: String,
    default_user_name: String,
    /// The folder notes actually go to, and whether MINUTELY_NOTES_DIR overrides the setting.
    notes_folder_in_use: String,
    notes_folder_overridden: bool,
    user_name_overridden: bool,
    models: Vec<&'static str>,
    /// None when macOS can't do it for this copy of the app (a development build).
    launch_at_login: Option<bool>,
    launch_at_login_needs_approval: bool,
    /// From the last checks: what "Use my calendar" means while it's unset.
    calendar_connected: Option<bool>,
    /// The window opens on Setup while a check is failing.
    setup_failing: bool,
}

fn view(app: &AppHandle, settings: Settings) -> View {
    let login = login_item::status();
    View {
        default_notes_folder: default_notes_folder().to_string_lossy().into_owned(),
        default_user_name: default_user_name(),
        notes_folder_in_use: settings.notes_folder_in_use().to_string_lossy().into_owned(),
        notes_folder_overridden: std::env::var_os("MINUTELY_NOTES_DIR").is_some_and(|v| !v.is_empty()),
        user_name_overridden: std::env::var("MINUTELY_USER_NAME").is_ok_and(|v| !v.trim().is_empty()),
        models: MODELS.to_vec(),
        launch_at_login: login.map(|s| s != login_item::Status::Off),
        launch_at_login_needs_approval: login == Some(login_item::Status::NeedsApproval),
        calendar_connected: *app.state::<Prefs>().calendar_connected.lock().unwrap(),
        setup_failing: app.state::<Prefs>().setup_failing(),
        settings,
    }
}

/// The first name of the macOS account's full name, as the CLI uses when no name is set.
fn default_user_name() -> String {
    #[cfg(target_os = "macos")]
    {
        let full = objc2_foundation::NSFullUserName().to_string();
        if let Some(first) = full.split_whitespace().next() {
            return first.to_string();
        }
    }
    "Me".into()
}

/// What the notes may call the user: their name as the CLI picks it, the macOS
/// account's names, and "Me" (the transcript's). Older notes may have another than newer ones.
pub fn user_names(app: &AppHandle) -> Vec<String> {
    let mut names = vec!["Me".to_string(), default_user_name()];
    names.extend(std::env::var("MINUTELY_USER_NAME"));
    names.extend(app.state::<Prefs>().get().user_name);
    #[cfg(target_os = "macos")]
    names.push(objc2_foundation::NSFullUserName().to_string());
    names
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> View {
    view(&app, app.state::<Prefs>().get())
}

/// Saves the settings and applies what changed. A hotkey another app holds is
/// refused, and nothing is saved. Off the main thread: a new notes folder is re-indexed.
#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> Result<View, String> {
    tauri::async_runtime::spawn_blocking(move || save(&app, settings)).await.map_err(|e| e.to_string())?
}

fn save(app: &AppHandle, settings: Settings) -> Result<View, String> {
    let prefs = app.state::<Prefs>();
    let old = prefs.get();
    let mut new = settings;
    if !MODELS.contains(&new.model.as_str()) {
        return Err(format!("There's no model called {}.", new.model));
    }
    if new.template != old.template && !crate::meetings::list_templates()?.contains(&new.template) {
        return Err(format!("There's no template called {}.", new.template));
    }
    new.keep_audio_days = new.keep_audio_days.min(3650);
    if new.hotkey.trim().is_empty() {
        new.hotkey = Settings::default().hotkey;
    }
    if new.dictation_hotkey.trim().is_empty() {
        new.dictation_hotkey = Settings::default().dictation_hotkey;
    }
    if new.dictation && new.dictation_hotkey == new.hotkey {
        return Err(format!("{} already starts and stops recording: pick another key for dictation.", new.hotkey));
    }
    if new.hotkey != old.hotkey {
        crate::change_hotkey(app, &old.hotkey, &new.hotkey)?;
    }
    if let Err(e) = crate::dictation::settings_changed(app, &old, &new) {
        if new.hotkey != old.hotkey {
            let _ = crate::change_hotkey(app, &new.hotkey, &old.hotkey);
        }
        return Err(e);
    }
    if let Err(e) = new.save() {
        if new.hotkey != old.hotkey {
            let _ = crate::change_hotkey(app, &new.hotkey, &old.hotkey);
        }
        let _ = crate::dictation::settings_changed(app, &new, &old);
        return Err(e);
    }
    // Read back, so blanks come back as the defaults.
    let saved = Settings::load();
    *prefs.current.lock().unwrap() = saved.clone();
    if saved.notes_folder_in_use() != old.notes_folder_in_use() {
        crate::meetings::folders_changed(app);
        let app = app.clone();
        std::thread::spawn(move || {
            let _ = checks(&app, None);
        });
    }
    if saved.appearance != old.appearance {
        apply_appearance(app, &saved.appearance);
    }
    if saved.keep_audio_days != old.keep_audio_days {
        crate::retention::run(app);
    }
    if saved.use_calendar != old.use_calendar {
        crate::calls::settings_changed(app);
    }
    Ok(view(app, saved))
}

/// First run: save what was chosen (which writes settings.json, so the window
/// doesn't come back) and close the window.
#[tauri::command]
pub async fn finish_setup(app: AppHandle, settings: Settings) -> Result<(), String> {
    save_settings(app.clone(), settings).await?;
    if let Some(window) = app.get_webview_window(SETUP) {
        let _ = window.hide();
        crate::update_dock(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<View, String> {
    login_item::set(enabled)?;
    Ok(view(&app, app.state::<Prefs>().get()))
}

/// One line of `notes check --json`.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CheckResult {
    id: String,
    name: String,
    state: String,
    detail: String,
    hint: Option<String>,
    action: Option<String>,
    /// For `download-models`: the size of the download.
    download_bytes: Option<u64>,
}

#[derive(Deserialize)]
struct CheckOutput {
    checks: Vec<CheckResult>,
}

/// Runs the checks (asking for the `microphone` or `accessibility` permission first if told to), and updates the tray.
#[tauri::command]
pub async fn run_checks(app: AppHandle, ask: Option<String>) -> Result<Vec<CheckResult>, String> {
    tauri::async_runtime::spawn_blocking(move || checks(&app, ask.as_deref())).await.map_err(|e| e.to_string())?
}

pub(crate) fn checks(app: &AppHandle, ask: Option<&str>) -> Result<Vec<CheckResult>, String> {
    let mut command = Command::new(sidecar()?);
    command.args(["check", "--json"]);
    match ask {
        Some("microphone") => drop(command.arg("--ask-microphone")),
        Some("accessibility") => drop(command.arg("--ask-accessibility")),
        _ => {}
    }
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("can't run notes check: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    let results = serde_json::from_str::<CheckOutput>(last)
        .map_err(|_| format!("notes check exited with {} and no result line", output.status))?
        .checks;
    let failing: Vec<&str> = results.iter().filter(|c| c.state == "problem").map(|c| c.name.as_str()).collect();
    if !failing.is_empty() {
        eprintln!("minutely: setup needs attention: {}", failing.join(", "));
    }
    *app.state::<Prefs>().setup_failing.lock().unwrap() = !failing.is_empty();
    *app.state::<Prefs>().models_missing.lock().unwrap() =
        results.iter().any(|c| c.state == "problem" && c.action.as_deref() == Some("download-models"));
    let connected = results.iter().find(|c| c.id == "calendar").map(|c| c.state == "ok");
    let was = std::mem::replace(&mut *app.state::<Prefs>().calendar_connected.lock().unwrap(), connected);
    crate::refresh_tray(app);
    if was != connected {
        crate::calls::settings_changed(app);
    }
    Ok(results)
}

/// Opens a System Settings pane for a check's action.
#[tauri::command]
pub fn open_system_settings(app: AppHandle, action: String) -> Result<(), String> {
    let url = match action.as_str() {
        "microphone-settings" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
        "audio-settings" => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        "accessibility-settings" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        "login-items" => "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
        _ => return Err(format!("unknown action {action}")),
    };
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Opens the third-party credits and licences. They're bundled as .txt, so they
/// open on a Mac with no app for Markdown.
#[tauri::command]
pub fn open_licences(app: AppHandle) -> Result<(), String> {
    let file = app.path().resource_dir().map_err(|e| e.to_string())?.join("THIRD_PARTY.txt");
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Launch at login through `SMAppService.mainApp`: the app itself is the login
/// item, so it shows as Minutely under Login Items and follows the app if it moves.
mod login_item {
    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Status {
        Off,
        On,
        /// Turned on, but switched off under System Settings → Login Items.
        NeedsApproval,
    }

    /// None when this copy of the app can't be a login item (not a bundled app).
    #[cfg(target_os = "macos")]
    pub fn status() -> Option<Status> {
        use objc2_service_management::{SMAppService, SMAppServiceStatus};
        if !bundled() {
            return None;
        }
        let status = unsafe { SMAppService::mainAppService().status() };
        Some(match status {
            SMAppServiceStatus::Enabled => Status::On,
            SMAppServiceStatus::RequiresApproval => Status::NeedsApproval,
            _ => Status::Off,
        })
    }

    #[cfg(target_os = "macos")]
    pub fn set(enabled: bool) -> Result<(), String> {
        use objc2_service_management::SMAppService;
        if !bundled() {
            return Err("Open at login only works in the built app, not a development build.".into());
        }
        let service = unsafe { SMAppService::mainAppService() };
        let result = unsafe { if enabled { service.registerAndReturnError() } else { service.unregisterAndReturnError() } };
        result.map_err(|e| format!("macOS refused: {}", e.localizedDescription()))
    }

    /// Running from an .app bundle (`…/Minutely.app/Contents/MacOS/minutely`).
    #[cfg(target_os = "macos")]
    fn bundled() -> bool {
        std::env::current_exe().is_ok_and(|exe| exe.components().any(|c| c.as_os_str().to_string_lossy().ends_with(".app")))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn status() -> Option<Status> {
        None
    }

    #[cfg(not(target_os = "macos"))]
    pub fn set(_enabled: bool) -> Result<(), String> {
        Err("Open at login isn't available on this system yet.".into())
    }
}
