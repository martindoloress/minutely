mod jobs;
mod notify;
mod recent;
mod recorder;
mod scratchpad;

use std::sync::Mutex;

use jobs::Jobs;
use recorder::{Phase, Recorder};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};

/// Starts or stops recording from any app. Step 8 makes it a setting.
const HOTKEY: &str = "CmdOrCtrl+Shift+R";

/// Registers the hotkey. If another app already has it, the menu still works.
fn register_hotkey(app: &AppHandle) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let result = app.global_shortcut().on_shortcut(HOTKEY, |app, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            recorder::toggle(app);
        }
    });
    if let Err(e) = result {
        eprintln!("minutely: can't register the hotkey {HOTKEY}: {e}");
    }
}

/// Menu items whose enabled state changes with the recording state.
pub(crate) struct TrayItems {
    menu: Menu<Wry>,
    /// The newest meeting files (recent.rs).
    recent: Submenu<Wry>,
    start: MenuItem<Wry>,
    stop: MenuItem<Wry>,
    scratchpad: MenuItem<Wry>,
    /// "Notes failed…", in the menu only while there's a failure to look at.
    problem: MenuItem<Wry>,
    problem_shown: Mutex<bool>,
}

/// Show a window, creating it on first use. Windows are never destroyed,
/// only hidden, so their state survives closing them.
fn show_window(app: &AppHandle, label: &str, title: &str, size: (f64, f64)) -> tauri::Result<()> {
    let window = match app.get_webview_window(label) {
        Some(window) => window,
        None => WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html#{label}").into()))
            .title(title)
            .inner_size(size.0, size.1)
            .build()?,
    };
    // An accessory app is never frontmost on its own, so bring it forward first.
    #[cfg(target_os = "macos")]
    app.show()?;
    window.show()?;
    window.unminimize()?;
    window.set_focus()?;
    Ok(())
}

/// Updates the menu, icon and tooltip from the recorder and the job queue. Called from any thread.
pub(crate) fn refresh_tray(app: &AppHandle) {
    let phase = app.state::<Recorder>().phase();
    let no_call_audio = phase == Phase::Recording && app.state::<Recorder>().others_silent();
    let jobs = app.state::<Jobs>();
    let pending = jobs.pending();
    let problems = jobs.has_problems();
    let items = app.state::<TrayItems>();
    let _ = items.start.set_enabled(phase == Phase::Idle);
    let _ = items.stop.set_enabled(matches!(phase, Phase::Starting | Phase::Recording));
    let _ = items.scratchpad.set_enabled(phase == Phase::Recording);
    // Menu changes block until the main thread runs them, so make them there
    // rather than hold a lock while waiting for it. The flag is only touched there.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let items = handle.state::<TrayItems>();
        let problems = handle.state::<Jobs>().has_problems();
        let mut shown = items.problem_shown.lock().unwrap();
        if problems != *shown {
            let _ = if problems { items.menu.insert(&items.problem, 0) } else { items.menu.remove(&items.problem) };
            *shown = problems;
        }
    });
    if let Some(tray) = app.tray_by_id("main") {
        // Recording wins over everything (with a warning while there's no call audio);
        // then a failure to look at; then work in progress.
        // The red dot and the warning triangle are in colour, the rest are templates.
        let _ = match (phase, problems, pending) {
            (Phase::Recording, _, _) if no_call_audio => {
                tray.set_icon(Some(tauri::include_image!("icons/tray-recording-warning.png")))
            }
            (Phase::Recording, _, _) => tray.set_icon(Some(tauri::include_image!("icons/tray-recording.png"))),
            (_, true, _) => tray.set_icon(Some(tauri::include_image!("icons/tray-warning.png"))),
            (_, false, 1..) => tray.set_icon_templated(Some(tauri::include_image!("icons/tray-processing.png"))),
            _ => tray.set_icon_templated(Some(tauri::include_image!("icons/tray.png"))),
        };
        let mut tooltip = match phase {
            Phase::Idle => "Minutely".to_string(),
            Phase::Starting => "Minutely: starting…".to_string(),
            Phase::Recording if no_call_audio => "Minutely: recording, but no call audio".to_string(),
            Phase::Recording => "Minutely: recording".to_string(),
            Phase::Stopping => "Minutely: stopping…".to_string(),
        };
        match pending {
            0 => {}
            1 => tooltip += "\nWriting notes…",
            n => tooltip += &format!("\nWriting notes ({n} meetings queued)…"),
        }
        if problems {
            tooltip += "\nNotes failed: see the menu";
        }
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

fn open_path(app: &AppHandle, path: &std::path::Path) -> tauri::Result<()> {
    use tauri_plugin_opener::OpenerExt;
    if let Err(e) = app.opener().open_path(path.to_string_lossy(), None::<&str>) {
        eprintln!("minutely: can't open {}: {e}", path.display());
    }
    Ok(())
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    // The accelerator is only shown here; the global shortcut does the work.
    let start = MenuItem::with_id(app, "start", "Start recording", true, Some(HOTKEY))?;
    let stop = MenuItem::with_id(app, "stop", "Stop", false, Some(HOTKEY))?;
    let scratchpad = MenuItem::with_id(app, "scratchpad", "Open scratchpad", false, None::<&str>)?;
    // Step 6 adds "Open notes" for the notes window; until then, the newest files.
    let recent = recent::submenu(app)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Minutely", true, None::<&str>)?;
    let problem = MenuItem::with_id(app, "problem", "⚠️ Notes failed…", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &start,
            &stop,
            &scratchpad,
            &PredefinedMenuItem::separator(app)?,
            &recent,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    TrayIconBuilder::with_id("main")
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .tooltip("Minutely")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            let result = match event.id.as_ref() {
                "start" => {
                    if let Err(message) = recorder::start(app) {
                        recorder::show_error(app, "Couldn't record", &message);
                    }
                    Ok(())
                }
                "stop" => Ok(recorder::stop(app)),
                "scratchpad" => scratchpad::show(app),
                "problem" => Ok(jobs::show_problem(app, None)),
                "notes-folder" => open_path(app, &recent::notes_dir(app)),
                id if id.starts_with("recent:") => open_path(app, std::path::Path::new(&id["recent:".len()..])),
                "settings" => show_window(app, "settings", "Minutely Settings", (520.0, 420.0)),
                "quit" => Ok(recorder::quit(app)),
                _ => Ok(()),
            };
            if let Err(err) = result {
                eprintln!("minutely: menu action {:?} failed: {err}", event.id);
            }
        })
        .build(app)?;

    app.manage(TrayItems { menu, recent, start, stop, scratchpad, problem, problem_shown: Mutex::new(false) });
    recent::refresh(app);
    app.manage(Recorder::default());
    app.manage(Jobs::new(app));
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![scratchpad::scratchpad_session, scratchpad::save_bullets])
        .setup(|app| {
            // Menu-bar only: no Dock icon and no app menu.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            eprintln!("minutely {} starting", app.package_info().version);
            build_tray(app.handle())?;
            notify::init(app.handle());
            register_hotkey(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing a window hides it; only Quit exits.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Minutely")
        .run(|_app, event| {
            // Keep running with no windows open. An explicit exit (Quit) has a code.
            if let RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        });
}
