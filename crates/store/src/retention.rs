//! Audio retention: a session's recordings (`me.wav`, `others.wav`) are deleted
//! once they're older than the "keep audio" setting. Everything else in the
//! session stays: the transcript, bullets, `meta.json` and the notes.
//!
//! The age is the recordings' own: the newer of the two files' modified times,
//! which is when the recording stopped. A session with no `transcript.txt`
//! keeps its audio whatever its age, because then the audio is the only copy of
//! the meeting. The files are deleted for good, not moved to the Trash: the
//! point is to free the disk.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::Store;

pub const AUDIO_FILES: [&str; 2] = ["me.wav", "others.wav"];

/// A session whose audio is old enough to go.
#[derive(Debug, Clone, PartialEq)]
pub struct OldAudio {
    pub session: PathBuf,
    pub files: Vec<PathBuf>,
    pub bytes: u64,
}

/// What a pass deleted.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Pruned {
    pub sessions: usize,
    pub bytes: u64,
}

/// Sessions whose audio is older than `days` at `now`. 0 days keeps audio for ever.
pub fn old_audio(store: &Store, days: u32, now: SystemTime) -> Vec<OldAudio> {
    if days == 0 {
        return Vec::new();
    }
    let Some(cutoff) = now.checked_sub(Duration::from_secs(u64::from(days) * 86_400)) else {
        return Vec::new();
    };
    let mut old = Vec::new();
    for id in store.ids() {
        let session = store.sessions.join(&id);
        if !session.join("transcript.txt").is_file() {
            continue;
        }
        let mut files = Vec::new();
        let mut bytes = 0;
        let mut newest = SystemTime::UNIX_EPOCH;
        for name in AUDIO_FILES {
            let path = session.join(name);
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if !meta.is_file() {
                continue;
            }
            bytes += meta.len();
            newest = newest.max(meta.modified().unwrap_or(now));
            files.push(path);
        }
        if !files.is_empty() && newest < cutoff {
            old.push(OldAudio { session, files, bytes });
        }
    }
    old
}

/// Deletes the audio [`old_audio`] finds, except in sessions `skip` names
/// (recording, or with a job queued or running).
pub fn prune_audio(store: &Store, days: u32, now: SystemTime, skip: impl Fn(&Path) -> bool) -> Pruned {
    let mut pruned = Pruned::default();
    for old in old_audio(store, days, now) {
        if skip(&old.session) {
            continue;
        }
        let mut freed = 0;
        for file in &old.files {
            let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
            match std::fs::remove_file(file) {
                Ok(()) => freed += size,
                Err(e) => eprintln!("minutely: can't delete {}: {e}", file.display()),
            }
        }
        if freed > 0 {
            pruned.sessions += 1;
            pruned.bytes += freed;
        }
    }
    pruned
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};

    const DAY: Duration = Duration::from_secs(86_400);

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        now: SystemTime,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { notes: dir.path().join("notes"), sessions: dir.path().join("sessions") };
        fs::create_dir_all(&store.notes).unwrap();
        fs::create_dir_all(&store.sessions).unwrap();
        Fixture { _dir: dir, store, now: SystemTime::now() }
    }

    /// A session whose audio stopped `age` ago, with or without a transcript.
    fn session(f: &Fixture, id: &str, age: Duration, transcript: bool) -> PathBuf {
        let path = f.store.sessions.join(id);
        fs::create_dir_all(&path).unwrap();
        for name in AUDIO_FILES {
            let file = File::create(path.join(name)).unwrap();
            file.set_len(1000).unwrap();
            file.set_modified(f.now - age).unwrap();
        }
        fs::write(path.join("meta.json"), "{}").unwrap();
        fs::write(path.join("bullets.md"), "- a bullet\n").unwrap();
        if transcript {
            fs::write(path.join("transcript.txt"), "[00:00] Me: hello\n").unwrap();
        }
        path
    }

    fn names(path: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(path).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn old_audio_goes_and_nothing_else() {
        let f = fixture();
        let old = session(&f, "2026-11-01_100000", 30 * DAY, true);
        let pruned = prune_audio(&f.store, 7, f.now, |_| false);
        assert_eq!(pruned, Pruned { sessions: 1, bytes: 2000 });
        assert_eq!(names(&old), ["bullets.md", "meta.json", "transcript.txt"]);
    }

    #[test]
    fn recent_audio_stays() {
        let f = fixture();
        let recent = session(&f, "2026-12-12_100000", 2 * DAY, true);
        assert_eq!(prune_audio(&f.store, 7, f.now, |_| false), Pruned::default());
        assert!(recent.join("me.wav").exists() && recent.join("others.wav").exists());
    }

    #[test]
    fn zero_days_keeps_everything() {
        let f = fixture();
        let old = session(&f, "2025-01-01_100000", 400 * DAY, true);
        assert_eq!(prune_audio(&f.store, 0, f.now, |_| false), Pruned::default());
        assert!(old.join("me.wav").exists());
    }

    #[test]
    fn no_transcript_keeps_its_audio() {
        let f = fixture();
        let old = session(&f, "2026-11-01_100000", 30 * DAY, false);
        assert!(old_audio(&f.store, 7, f.now).is_empty());
        prune_audio(&f.store, 7, f.now, |_| false);
        assert!(old.join("me.wav").exists() && old.join("others.wav").exists());
    }

    #[test]
    fn sessions_in_use_are_skipped() {
        let f = fixture();
        let busy = session(&f, "2026-11-01_100000", 30 * DAY, true);
        let idle = session(&f, "2026-11-02_100000", 30 * DAY, true);
        assert_eq!(old_audio(&f.store, 7, f.now).len(), 2);
        let pruned = prune_audio(&f.store, 7, f.now, |s| s == busy);
        assert_eq!(pruned.sessions, 1);
        assert!(busy.join("me.wav").exists());
        assert!(!idle.join("me.wav").exists());
    }

    #[test]
    fn one_track_is_enough() {
        let f = fixture();
        let old = session(&f, "2026-11-01_100000", 30 * DAY, true);
        fs::remove_file(old.join("others.wav")).unwrap();
        assert_eq!(prune_audio(&f.store, 7, f.now, |_| false), Pruned { sessions: 1, bytes: 1000 });
        assert!(!old.join("me.wav").exists());
    }
}
