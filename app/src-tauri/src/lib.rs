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

/// Placeholder until the sidecar is wired up (step 2): only flips the menu state.
fn set_recording(app: &AppHandle, recording: bool) {
    let items = app.state::<TrayItems>();
    let _ = items.start.set_enabled(!recording);
    let _ = items.stop.set_enabled(recording);
    if let Some(tray) = app.tray_by_id("main") {
        // Recording: a red dot in colour. Idle: the page icon, drawn as a template.
        let _ = if recording {
            tray.set_icon(Some(tauri::include_image!("icons/tray-recording.png")))
        } else {
            tray.set_icon_templated(Some(tauri::include_image!("icons/tray.png")))
        };
        let _ = tray.set_tooltip(Some(if recording { "Minutely: recording" } else { "Minutely" }));
    }
    eprintln!("minutely: recording = {recording} (sidecar not wired yet)");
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
                "start" => Ok(set_recording(app, true)),
                "stop" => Ok(set_recording(app, false)),
                "notes" => show_window(app, "notes", "Minutely Notes", (900.0, 600.0)),
                "settings" => show_window(app, "settings", "Minutely Settings", (520.0, 420.0)),
                "quit" => Ok(app.exit(0)),
                _ => Ok(()),
            };
            if let Err(err) = result {
                eprintln!("minutely: menu action {:?} failed: {err}", event.id);
            }
        })
        .build(app)?;

    app.manage(TrayItems { start, stop });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Menu-bar only: no Dock icon and no app menu.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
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
