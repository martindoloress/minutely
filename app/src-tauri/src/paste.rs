//! Puts dictated text where the cursor is (milestone 7, step 3): save what's on the
//! clipboard, put the text there, press ⌘V for you, then put the clipboard back.
//!
//! Pressing keys for you needs macOS's Accessibility permission (Setup asks for it
//! to read Teams' names). Without it the text is left on the clipboard and a
//! notification says to press ⌘V.

use std::thread;
use std::time::Duration;

use tauri::AppHandle;

use crate::notify;

/// Long enough for the app in front to read the clipboard after ⌘V.
const RESTORE_AFTER: Duration = Duration::from_millis(500);

pub(crate) fn text(_app: &AppHandle, text: &str) {
    #[cfg(target_os = "macos")]
    mac::paste(text);
}

/// Whether `text` can press ⌘V for you (Accessibility), or will only copy.
pub(crate) fn can_paste() -> bool {
    #[cfg(target_os = "macos")]
    return unsafe { mac::AXIsProcessTrusted() } != 0;
    #[cfg(not(target_os = "macos"))]
    false
}

/// Just puts it on the clipboard (Copy in the Dictations window).
pub(crate) fn copy(text: &str) {
    #[cfg(target_os = "macos")]
    mac::copy(text);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting};
    use objc2_foundation::{NSArray, NSData, NSString};

    use super::*;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        pub(super) fn AXIsProcessTrusted() -> u8;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> *mut c_void;
        fn CGEventCreateKeyboardEvent(source: *mut c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    const COMBINED_SESSION_STATE: i32 = 0;
    const SESSION_EVENT_TAP: u32 = 1;
    const FLAG_COMMAND: u64 = 0x0010_0000;
    /// V on an ANSI keyboard.
    const KEY_V: u16 = 9;
    /// Clipboard managers leave items with this type out of their history
    /// (nspasteboard.org).
    const TRANSIENT: &str = "org.nspasteboard.TransientType";

    /// One clipboard item: each of its types with its bytes.
    type Saved = Vec<Vec<(Retained<NSString>, Retained<NSData>)>>;

    fn save(board: &NSPasteboard) -> Saved {
        let Some(items) = board.pasteboardItems() else { return Vec::new() };
        items
            .iter()
            .map(|item| item.types().iter().filter_map(|t| item.dataForType(&t).map(|d| (t.clone(), d))).collect())
            .collect()
    }

    fn write(board: &NSPasteboard, items: Vec<Retained<NSPasteboardItem>>) {
        board.clearContents();
        let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
            items.into_iter().map(ProtocolObject::from_retained).collect();
        board.writeObjects(&NSArray::from_retained_slice(&objects));
    }

    fn restore(board: &NSPasteboard, saved: Saved) {
        let items = saved
            .into_iter()
            .map(|types| {
                let item = NSPasteboardItem::new();
                for (t, d) in types {
                    item.setData_forType(&d, &t);
                }
                item
            })
            .collect();
        write(board, items);
    }

    fn press_paste() {
        unsafe {
            let source = CGEventSourceCreate(COMBINED_SESSION_STATE);
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, KEY_V, down);
                if event.is_null() {
                    continue;
                }
                // Only ⌘, whatever is still held: ⌥ would make it "Paste and Match Style".
                CGEventSetFlags(event, FLAG_COMMAND);
                CGEventPost(SESSION_EVENT_TAP, event);
                CFRelease(event);
            }
            if !source.is_null() {
                CFRelease(source);
            }
        }
    }

    pub(super) fn copy(text: &str) {
        let board = NSPasteboard::generalPasteboard();
        let item = NSPasteboardItem::new();
        item.setData_forType(&NSData::with_bytes(text.as_bytes()), unsafe { NSPasteboardTypeString });
        write(&board, vec![item]);
    }

    pub(super) fn paste(text: &str) {
        let board = NSPasteboard::generalPasteboard();
        let trusted = unsafe { AXIsProcessTrusted() } != 0;
        let saved = if trusted { save(&board) } else { Vec::new() };

        let item = NSPasteboardItem::new();
        item.setData_forType(&NSData::with_bytes(text.as_bytes()), unsafe { NSPasteboardTypeString });
        if trusted {
            item.setData_forType(&NSData::new(), &NSString::from_str(TRANSIENT));
        }
        write(&board, vec![item]);

        if !trusted {
            eprintln!("minutely: dictation: no Accessibility permission, left on the clipboard");
            notify::post(
                "dictation:",
                "Dictation copied: press ⌘V",
                "To paste it for you, Minutely needs Accessibility: turn on Read names from Teams in Settings → Setup.",
            );
            return;
        }
        let ours = board.changeCount();
        press_paste();
        thread::sleep(RESTORE_AFTER);
        // Something else was copied meanwhile: keep that.
        if board.changeCount() == ours {
            restore(&board, saved);
        }
    }
}
