//! Deletes old audio (`store::retention`): at launch, every hour after that,
//! and straight after the "keep audio" setting is saved. Hourly rather than
//! daily because a long sleep stretches while the laptop sleeps; a pass is a
//! listing of the sessions folder, so it costs nothing.

use std::time::{Duration, SystemTime};

use store::retention::{old_audio, prune_audio};
use tauri::{AppHandle, Manager};

use crate::meetings::{busy, store};
use crate::settings::Prefs;

const EVERY: Duration = Duration::from_secs(60 * 60);

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        run(&app);
        std::thread::sleep(EVERY);
    });
}

/// One pass with the setting in use.
pub fn run(app: &AppHandle) {
    let days = app.state::<Prefs>().get().keep_audio_days;
    // Keep who talked when before the audio goes, for meetings from before waveforms.
    for old in old_audio(&store(), days, SystemTime::now()) {
        crate::waveform::ensure(app, &old.session);
    }
    let pruned = prune_audio(&store(), days, SystemTime::now(), |session| busy(app, session).is_some());
    if pruned.sessions > 0 {
        let s = if pruned.sessions == 1 { "" } else { "s" };
        eprintln!("minutely: deleted the audio of {} meeting{s} ({:.1} MB)", pruned.sessions, pruned.bytes as f64 / 1e6);
    }
}

/// How many meetings would lose their audio now if audio were kept for `days`,
/// so the Settings window can ask first.
#[tauri::command]
pub fn audio_to_delete(days: u32) -> usize {
    old_audio(&store(), days, SystemTime::now()).len()
}
