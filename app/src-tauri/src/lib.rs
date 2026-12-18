mod applog;
mod calls;
mod connect;
mod diagnostics;
mod dictation;
mod history;
mod jobs;
mod meetings;
mod models;
mod notify;
mod paste;
mod pill;
mod recorder;
mod retention;
mod scratchpad;
mod settings;
mod sync;
mod voices;
mod waveform;

use std::sync::Mutex;

use jobs::Jobs;
use recorder::{Phase, Recorder};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};

/// Registers a hotkey that starts or stops recording from any app.
fn register_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
    let shortcut: Shortcut = hotkey.parse().map_err(|_| format!("{hotkey} isn't a key combination Minutely can use."))?;
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                recorder::toggle(app);
            }
        })
        .map_err(|e| format!("Couldn't use {hotkey}: another app may have it ({e})."))
}

/// Swaps the hotkey: the new one is registered before the old one is let go, so a
/// combination another app holds is refused and the old one keeps working.
pub(crate) fn change_hotkey(app: &AppHandle, old: &str, new: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    if old == new {
        return Ok(());
    }
    register_hotkey(app, new)?;
    if let Err(e) = app.global_shortcut().unregister(old) {
        eprintln!("minutely: can't let go of the old hotkey {old}: {e}");
    }
    show_hotkey(app, new);
    Ok(())
}

/// The menu shows the hotkey; the global shortcut does the work.
fn show_hotkey(app: &AppHandle, hotkey: &str) {
    let handle = app.clone();
    let hotkey = hotkey.to_string();
    let _ = app.run_on_main_thread(move || {
        let items = handle.state::<TrayItems>();
        for item in [&items.start, &items.stop] {
            if let Err(e) = item.set_accelerator(Some(hotkey.as_str())) {
                eprintln!("minutely: can't show the hotkey {hotkey} in the menu: {e}");
            }
        }
    });
}

/// Menu items whose enabled state changes with the recording state.
pub(crate) struct TrayItems {
    menu: Menu<Wry>,
    start: MenuItem<Wry>,
    stop: MenuItem<Wry>,
    scratchpad: MenuItem<Wry>,
    /// Today's calendar events (calls.rs fills it).
    meetings: Submenu<Wry>,
    /// "Notes failed…", in the menu only while there's a failure to look at.
    problem: MenuItem<Wry>,
    problem_shown: Mutex<bool>,
    /// "Finish setup…", in the menu only while a setup check is failing.
    setup: MenuItem<Wry>,
    setup_shown: Mutex<bool>,
}

/// Show a window, creating it on first use. Windows are never destroyed,
/// only hidden, so their state survives closing them.
pub(crate) fn show_window(app: &AppHandle, label: &str, title: &str, size: (f64, f64)) -> tauri::Result<()> {
    let window = match app.get_webview_window(label) {
        Some(window) => window,
        None => {
            let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html#{label}").into()))
                .title(title)
                .inner_size(size.0, size.1);
            // The paper of the notes, Settings, Setup and Dictations windows runs up under a
            // see-through title bar (milestone 8). The page draws a drag strip there.
            #[cfg(target_os = "macos")]
            let builder = if matches!(label, "notes" | "settings" | "setup" | history::LABEL) {
                builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true)
            } else {
                builder
            };
            builder.build()?
        }
    };
    // An accessory app is never frontmost on its own, so bring it forward first.
    #[cfg(target_os = "macos")]
    app.show()?;
    window.show()?;
    window.unminimize()?;
    window.set_focus()?;
    update_dock(app);
    Ok(())
}

/// Minutely lives in the menu bar, but while the notes, Settings or Setup
/// window is open it also shows in the Dock and ⌘-Tab, so a window that's gone
/// behind others (or been minimised) can be found again. The scratchpad floats
/// above everything, so it doesn't count. Call after showing or hiding a window.
pub(crate) fn update_dock(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let open = app.webview_windows().iter().any(|(label, window)| {
            label != scratchpad::LABEL
                && label != pill::LABEL
                && (window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false))
        });
        let policy = if open { tauri::ActivationPolicy::Regular } else { tauri::ActivationPolicy::Accessory };
        let _ = app.set_activation_policy(policy);
        // A dev build isn't an app bundle, so the Dock would show a generic icon.
        #[cfg(debug_assertions)]
        if open {
            let _ = app.run_on_main_thread(dev_dock_icon);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[cfg(all(target_os = "macos", debug_assertions))]
fn dev_dock_icon() {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let data = NSData::with_bytes(include_bytes!("../icons/icon.png"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

/// Updates the menu, icon and tooltip from the recorder and the job queue. Called from any thread.
pub(crate) fn refresh_tray(app: &AppHandle) {
    let phase = app.state::<Recorder>().phase();
    let _ = app.emit_to("notes", "recording-phase", phase.name());
    let no_call_audio = phase == Phase::Recording && app.state::<Recorder>().others_silent();
    let no_mic = phase == Phase::Recording && app.state::<Recorder>().mic_silent();
    let jobs = app.state::<Jobs>();
    let pending = jobs.pending();
    let problems = jobs.has_problems();
    let setup_failing = app.state::<settings::Prefs>().setup_failing();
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
        let setup_failing = handle.state::<settings::Prefs>().setup_failing();
        for (item, shown, wanted) in [
            (&items.setup, &items.setup_shown, setup_failing),
            (&items.problem, &items.problem_shown, problems),
        ] {
            let mut shown = shown.lock().unwrap();
            if wanted != *shown {
                let _ = if wanted { items.menu.insert(item, 0) } else { items.menu.remove(item) };
                *shown = wanted;
            }
        }
    });
    if let Some(tray) = app.tray_by_id("main") {
        // Recording wins over everything (with a warning while there's no call audio or no mic);
        // then a failure or a failing setup check to look at; then work in progress.
        // Recording (red) and the warning icons are in colour, the rest are templates.
        let _ = match (phase, problems || setup_failing, pending) {
            (Phase::Recording, _, _) if no_call_audio || no_mic => {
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
            Phase::Recording if no_mic => "Minutely: recording, but not your mic".to_string(),
            Phase::Recording if no_call_audio => "Minutely: recording, but no call audio".to_string(),
            Phase::Recording => "Minutely: recording".to_string(),
            Phase::Stopping => "Minutely: stopping…".to_string(),
        };
        match app.state::<dictation::Dictation>().status() {
            dictation::Status::Idle => {}
            dictation::Status::Listening => tooltip += "\nDictating…",
            dictation::Status::Transcribing => tooltip += "\nTranscribing dictation…",
        }
        match pending {
            0 => {}
            1 => tooltip += "\nWriting notes…",
            n => tooltip += &format!("\nWriting notes ({n} meetings queued)…"),
        }
        if problems {
            tooltip += "\nNotes failed: see the menu";
        }
        if setup_failing {
            tooltip += "\nSetup needs attention: see the menu";
        }
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    // The accelerator is only shown here; the global shortcut does the work.
    let hotkey = app.state::<settings::Prefs>().get().hotkey;
    let start = MenuItem::with_id(app, "start", "Start recording", true, Some(hotkey.as_str()))?;
    let stop = MenuItem::with_id(app, "stop", "Stop", false, Some(hotkey.as_str()))?;
    let scratchpad = MenuItem::with_id(app, "scratchpad", "Open scratchpad", false, None::<&str>)?;
    let meetings = Submenu::with_id(app, "meetings", "Meetings", true)?;
    history::init(app);
    let notes = MenuItem::with_id(app, "notes", "Open notes", true, None::<&str>)?;
    let actions = MenuItem::with_id(app, "my-actions", "My actions", true, None::<&str>)?;
    let dictations = MenuItem::with_id(app, "dictations", "Dictations", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Minutely", true, None::<&str>)?;
    let problem = MenuItem::with_id(app, "problem", "⚠️ Notes failed…", true, None::<&str>)?;
    let setup = MenuItem::with_id(app, "setup", "⚠️ Finish setup…", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &start,
            &stop,
            &scratchpad,
            &meetings,
            &PredefinedMenuItem::separator(app)?,
            &notes,
            &actions,
            &dictations,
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
                "problem" => Ok(jobs::show_problem(app)),
                "notes" => Ok(meetings::open(app, None)),
                "my-actions" => Ok(meetings::open_actions(app)),
                "dictations" => history::open(app),
                "settings" => settings::open_settings(app),
                "setup" => settings::open_setup_tab(app),
                "quit" => Ok(recorder::quit(app)),
                id => {
                    calls::menu_event(app, id);
                    Ok(())
                }
            };
            if let Err(err) = result {
                eprintln!("minutely: menu action {:?} failed: {err}", event.id);
            }
        })
        .build(app)?;

    app.manage(TrayItems {
        menu,
        start,
        stop,
        scratchpad,
        meetings,
        problem,
        problem_shown: Mutex::new(false),
        setup,
        setup_shown: Mutex::new(false),
    });
    app.manage(meetings::Requested::default());
    app.manage(sync::Syncing::default());
    app.manage(Recorder::default());
    app.manage(Jobs::new(app));
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    applog::init();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            scratchpad::scratchpad_session,
            scratchpad::save_bullets,
            scratchpad::choose_meeting,
            meetings::list_meetings,
            meetings::get_meeting,
            meetings::requested_meeting,
            meetings::my_actions,
            meetings::set_action_done,
            meetings::open_in_editor,
            meetings::rename_meeting,
            meetings::list_templates,
            meetings::regenerate_meeting,
            meetings::transcribe_meeting,
            meetings::copy_prompt,
            meetings::save_pasted_notes,
            meetings::delete_meetings,
            meetings::search_meetings,
            voices::meeting_voices,
            voices::name_voices,
            voices::voice_clip,
            waveform::make_waveform,
            sync::calendar_events,
            sync::sync_meeting,
            settings::get_settings,
            settings::save_settings,
            settings::finish_setup,
            settings::set_launch_at_login,
            settings::run_checks,
            settings::open_system_settings,
            settings::open_licences,
            models::download_models,
            models::cancel_model_download,
            models::model_download_status,
            connect::claude_connections,
            connect::connect_claude,
            diagnostics::collect_logs,
            retention::audio_to_delete,
            recorder::recording_phase,
            recorder::toggle_recording,
            history::open_dictations,
            history::list_dictations,
            history::copy_dictation,
            history::clear_dictations,
        ])
        .setup(|app| {
            // Menu-bar only until a window opens (see update_dock).
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            eprintln!("minutely {} starting", app.package_info().version);
            settings::init(app.handle());
            models::init(app.handle());
            build_tray(app.handle())?;
            meetings::init(app.handle());
            notify::init(app.handle());
            calls::init(app.handle());
            let hotkey = app.state::<settings::Prefs>().get().hotkey;
            if let Err(e) = register_hotkey(app.handle(), &hotkey) {
                // The menu still works.
                eprintln!("minutely: {e}");
            }
            dictation::init(app.handle());
            settings::start(app.handle());
            retention::start(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing a window hides it; only Quit exits.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                update_dock(window.app_handle());
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Minutely")
        .run(|app, event| match event {
            // Keep running with no windows open. An explicit exit (Quit) has a code.
            RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            // The Dock icon was clicked: bring back any minimised windows.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => {
                for (label, window) in app.webview_windows() {
                    if label != scratchpad::LABEL && window.is_minimized().unwrap_or(false) {
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                }
            }
            _ => {}
        });
}
