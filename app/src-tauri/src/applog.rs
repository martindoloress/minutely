//! The app's log, `~/Library/Logs/Minutely/app.log`.
//!
//! An app opened from Finder has its stderr pointed at /dev/null, so everything the
//! app prints (its own `eprintln!` lines, the recorder's and the `notes` sidecar's,
//! which inherit stderr) would be lost. Here stderr becomes a pipe, and a thread
//! writes each line to the log with a timestamp. In `tauri dev` stderr is the
//! terminal, and stays so.
//!
//! The log is meant to be safe to send: lines name a meeting by its session
//! folder, never by its title, and never hold transcript or notes text.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, IsTerminal, Write};
use std::os::fd::FromRawFd;
use std::path::PathBuf;

/// At startup a log bigger than this becomes `app.log.1`.
const MAX_BYTES: u64 = 1_000_000;

/// `~/Library/Logs/Minutely`.
pub(crate) fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library").join("Logs").join("Minutely")
}

pub(crate) fn path() -> PathBuf {
    dir().join("app.log")
}

/// Sends stderr to the log, unless it's a terminal. Call it first thing.
pub fn init() {
    if std::io::stderr().is_terminal() {
        return;
    }
    if let Err(e) = redirect() {
        // Nowhere to say it but stderr, which is probably /dev/null.
        eprintln!("minutely: no log file: {e}");
    }
}

fn redirect() -> std::io::Result<()> {
    fs::create_dir_all(dir())?;
    let path = path();
    if fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = fs::rename(&path, dir().join("app.log.1"));
    }
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;

    let mut fds = [0; 2];
    // SAFETY: pipe fills the two descriptors; dup2 points stderr at the write end.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if libc::dup2(fds[1], libc::STDERR_FILENO) < 0 {
            return Err(std::io::Error::last_os_error());
        }
        libc::close(fds[1]);
        // The read end isn't for the sidecars.
        libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC);
    }
    // SAFETY: fds[0] is ours and open; the File owns it from here.
    let reader = unsafe { File::from_raw_fd(fds[0]) };

    std::thread::Builder::new().name("log".into()).spawn(move || {
        // The thread must keep reading whatever happens, or a full pipe would stall
        // every thread that writes to stderr.
        for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let _ = writeln!(file, "{} {}", now(), line.trim_end_matches('\r'));
        }
    })?;
    Ok(())
}

/// Local time, `2026-12-15 14:03:07`.
fn now() -> String {
    // SAFETY: localtime_r writes into the tm we pass it.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return t.to_string();
        }
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

/// The time for a folder name, `2026-12-15_140307`.
pub(crate) fn stamp() -> String {
    now().replace(' ', "_").replace(':', "")
}
