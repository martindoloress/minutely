mod recorder;

use recorder::{Phase, Recorder};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};

/// Menu items whose enabled state changes with the recording state.
struct TrayItems {
    start: MenuItem<Wry>,
    stop: MenuItem<Wry>,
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

/// Updates the menu, icon and tooltip from the recorder's state. Called from any thread.
pub(crate) fn refresh_tray(app: &AppHandle) {
    let state = app.state::<Recorder>();
    let phase = state.phase();
    let jobs = state.jobs();
    let items = app.state::<TrayItems>();
    let _ = items.start.set_enabled(phase == Phase::Idle);
    let _ = items.stop.set_enabled(matches!(phase, Phase::Starting | Phase::Recording));
    if let Some(tray) = app.tray_by_id("main") {
        // Recording: a red dot in colour. Otherwise the page icon, drawn as a template.
        // Step 3 adds processing and warning icons.
        let _ = if phase == Phase::Recording {
            tray.set_icon(Some(tauri::include_image!("icons/tray-recording.png")))
        } else {
            tray.set_icon_templated(Some(tauri::include_image!("icons/tray.png")))
        };
        let tooltip = match (phase, jobs) {
            (Phase::Starting, _) => "Minutely: starting…".to_string(),
            (Phase::Recording, _) => "Minutely: recording".to_string(),
            (Phase::Stopping, _) => "Minutely: stopping…".to_string(),
            (Phase::Idle, 0) => "Minutely".to_string(),
            (Phase::Idle, _) => "Minutely: writing notes…".to_string(),
        };
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let start = MenuItem::with_id(app, "start", "Start recording", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop", false, None::<&str>)?;
    let notes = MenuItem::with_id(app, "notes", "Open notes", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Minutely", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &start,
            &stop,
            &PredefinedMenuItem::separator(app)?,
            &notes,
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
                "notes" => show_window(app, "notes", "Minutely Notes", (900.0, 600.0)),
                "settings" => show_window(app, "settings", "Minutely Settings", (520.0, 420.0)),
                "quit" => Ok(recorder::quit(app)),
                _ => Ok(()),
            };
            if let Err(err) = result {
                eprintln!("minutely: menu action {:?} failed: {err}", event.id);
            }
        })
        .build(app)?;

    app.manage(TrayItems { start, stop });
    app.manage(Recorder::default());
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Menu-bar only: no Dock icon and no app menu.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            eprintln!("minutely {} starting", app.package_info().version);
            build_tray(app.handle())?;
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
