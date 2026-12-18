//! The dictation pill (milestone 7, step 4; its paper look and states in milestone
//! 8, step 5): a small capsule at the bottom centre of the screen you're typing on
//! (the focused window's, else the pointer's). It shows Listening with a waveform,
//! and above it a caption of what whisper has heard so far; then Writing… while
//! transcribing or polishing; then, for a moment, Pasted, Copied (no
//! Accessibility) or the error. The window is bigger than the capsule, to leave the caption room; the
//! rest of it is see-through. It never takes focus (the paste must go to the app
//! you were in) and clicks go through it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub(crate) const LABEL: &str = "pill";
/// Counts each showing, so a hide meant for the last dictation leaves a new one be.
static SHOWINGS: AtomicU64 = AtomicU64::new(0);

/// The capsule is 150 × 42 at the bottom centre of this; the caption sits above it.
const SIZE: (f64, f64) = (480.0, 124.0);
/// Above the bottom of the screen's usable area (the Dock).
const MARGIN: f64 = 72.0;

/// Makes the window, hidden, so the first dictation doesn't wait for a webview.
pub(crate) fn create(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(format!("index.html#{LABEL}").into()))
        .title("Dictation")
        .inner_size(SIZE.0, SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build();
    match built {
        Ok(window) => {
            let _ = window.set_ignore_cursor_events(true);
        }
        Err(e) => eprintln!("minutely: dictation: can't make the pill: {e}"),
    }
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

/// Shows it on the screen of the window you're typing into: with three
/// monitors you may be looking at one while the pointer sits on another. Falls
/// back to the pointer's screen. Called from any thread.
pub(crate) fn show(app: &AppHandle) {
    let Some(window) = window(app) else { return };
    SHOWINGS.fetch_add(1, Ordering::SeqCst);
    if window.is_visible().unwrap_or(false) {
        return;
    }
    if let Some(monitor) = focused_monitor(app).or_else(|| pointer_monitor(app)) {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let x = area.position.x as f64 + (area.size.width as f64 - SIZE.0 * scale) / 2.0;
        let y = area.position.y as f64 + area.size.height as f64 - (SIZE.1 + MARGIN) * scale;
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    let _ = window.show();
}

fn pointer_monitor(app: &AppHandle) -> Option<Monitor> {
    let cursor = app.cursor_position().ok()?;
    app.monitor_from_point(cursor.x, cursor.y).ok().flatten()
}

/// The monitor holding the centre of the focused window.
fn focused_monitor(app: &AppHandle) -> Option<Monitor> {
    #[cfg(target_os = "macos")]
    {
        let (x, y) = focus::centre()?;
        // Both are in points from the top left of the main screen once each
        // monitor's pixels are divided by its own scale.
        app.available_monitors().ok()?.into_iter().find(|m| {
            let k = m.scale_factor();
            let (left, top) = (m.position().x as f64 / k, m.position().y as f64 / k);
            let (w, h) = (m.size().width as f64 / k, m.size().height as f64 / k);
            x >= left && x < left + w && y >= top && y < top + h
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        None
    }
}

/// Where the focused window is, through Accessibility (which pasting needs too).
#[cfg(target_os = "macos")]
mod focus {
    use std::ffi::c_void;
    use std::ptr;

    use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
    use core_foundation::string::{CFString, CFStringRef};

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateSystemWide() -> CFTypeRef;
        fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
        fn AXUIElementCopyAttributeValue(element: CFTypeRef, attribute: CFStringRef, value: *mut CFTypeRef) -> i32;
        fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> u8;
    }

    const CG_POINT: u32 = 1;
    const CG_SIZE: u32 = 2;

    struct Owned(CFTypeRef);

    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }

    fn attribute(element: &Owned, name: &str) -> Option<Owned> {
        let name = CFString::new(name);
        let mut value: CFTypeRef = ptr::null();
        let error = unsafe { AXUIElementCopyAttributeValue(element.0, name.as_concrete_TypeRef(), &mut value) };
        (error == 0 && !value.is_null()).then(|| Owned(value))
    }

    fn pair(element: &Owned, name: &str, kind: u32) -> Option<(f64, f64)> {
        let value = attribute(element, name)?;
        let mut out = [0.0f64; 2];
        (unsafe { AXValueGetValue(value.0, kind, out.as_mut_ptr().cast()) } != 0).then_some((out[0], out[1]))
    }

    /// The focused window's centre, in points from the top left of the main screen.
    pub(super) fn centre() -> Option<(f64, f64)> {
        if unsafe { AXIsProcessTrusted() } == 0 {
            return None;
        }
        let system = unsafe { AXUIElementCreateSystemWide() };
        if system.is_null() {
            return None;
        }
        let system = Owned(system);
        // A hung app mustn't hold up the pill.
        unsafe { AXUIElementSetMessagingTimeout(system.0, 0.2) };
        let app = attribute(&system, "AXFocusedApplication")?;
        let window = attribute(&app, "AXFocusedWindow").or_else(|| attribute(&app, "AXMainWindow"))?;
        let (x, y) = pair(&window, "AXPosition", CG_POINT)?;
        let (w, h) = pair(&window, "AXSize", CG_SIZE)?;
        Some((x + w / 2.0, y + h / 2.0))
    }
}

pub(crate) fn hide(app: &AppHandle) {
    if let Some(window) = window(app) {
        let _ = window.hide();
    }
}

/// Hides it after `delay`, unless it's been shown again meanwhile.
pub(crate) fn hide_after(app: &AppHandle, delay: Duration) {
    let showing = SHOWINGS.load(Ordering::SeqCst);
    let app = app.clone();
    thread::spawn(move || {
        thread::sleep(delay);
        if SHOWINGS.load(Ordering::SeqCst) == showing {
            hide(&app);
        }
    });
}

/// What's been heard so far, for the caption; "" clears it. Never logged.
pub(crate) fn caption(app: &AppHandle, text: &str) {
    let _ = app.emit_to(LABEL, "dictation-caption", text);
}

/// The status and mic level, for the page.
pub(crate) fn update(app: &AppHandle, event: impl serde::Serialize + Clone) {
    let _ = app.emit_to(LABEL, "dictation", event);
}
