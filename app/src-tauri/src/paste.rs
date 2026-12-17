//! Puts dictated text where the cursor is. Step 3 of milestone 7 pastes it; until
//! then it's only put on the clipboard.

use tauri::AppHandle;

pub(crate) fn text(_app: &AppHandle, text: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    if let Ok(mut child) = Command::new("/usr/bin/pbcopy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}
