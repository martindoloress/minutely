//! "Collect logs" in Settings: copies what's safe to send into
//! `~/Library/Logs/Minutely/minutely-logs-<time>/` and shows it in Finder.
//!
//! The logs sit in the session folders next to the audio, transcript and notes,
//! so they're copied out one by one and never the folder. Nothing a meeting said
//! goes in: no audio, transcript (`transcript.txt`, `me.json`, `others.json`),
//! bullets, prompt, notes or meeting file.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

/// How many of the latest sessions to take logs from.
const SESSIONS: usize = 5;

/// Copied as they are: neither holds anything said in the meeting.
const AS_IS: [&str; 2] = ["recorder.log", "meta.json"];

/// The fields of Claude Code's result that say how it went, not what it wrote.
const CLAUDE_FIELDS: [&str; 9] = [
    "is_error",
    "subtype",
    "duration_ms",
    "duration_api_ms",
    "num_turns",
    "stop_reason",
    "total_cost_usd",
    "usage",
    "modelUsage",
];

#[tauri::command]
pub async fn collect_logs(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let out = crate::applog::dir().join(format!("minutely-logs-{}", crate::applog::stamp()));
        let checks = match crate::settings::checks(&app, None) {
            Ok(results) => serde_json::to_value(results).map_err(|e| e.to_string())?,
            Err(e) => Value::String(e),
        };
        collect(&out, &store::data_dir().join("sessions"), &crate::applog::dir(), &checks)?;
        eprintln!("minutely: logs collected in {}", out.display());
        app.opener().reveal_item_in_dir(&out).map_err(|e| e.to_string())?;
        Ok(out.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Fills `out` from the app's logs in `logs` and the latest sessions in `sessions`.
pub(crate) fn collect(out: &Path, sessions: &Path, logs: &Path, checks: &Value) -> Result<(), String> {
    let fail = |what: &str, e: std::io::Error| format!("Couldn't collect the logs ({what}: {e}).");
    fs::create_dir_all(out).map_err(|e| fail("making the folder", e))?;
    for name in ["app.log", "app.log.1"] {
        if logs.join(name).is_file() {
            fs::copy(logs.join(name), out.join(name)).map_err(|e| fail(name, e))?;
        }
    }
    let checks = serde_json::to_string_pretty(checks).unwrap_or_default();
    fs::write(out.join("checks.json"), checks + "\n").map_err(|e| fail("checks.json", e))?;

    for session in latest(sessions) {
        let to = out.join(session.file_name().unwrap_or_default());
        fs::create_dir_all(&to).map_err(|e| fail("a session folder", e))?;
        for name in AS_IS {
            if session.join(name).is_file() {
                fs::copy(session.join(name), to.join(name)).map_err(|e| fail(name, e))?;
            }
        }
        if let Ok(log) = fs::read_to_string(session.join("whisper.log")) {
            fs::write(to.join("whisper.log"), without_transcript(&log)).map_err(|e| fail("whisper.log", e))?;
        }
        if let Ok(text) = fs::read_to_string(session.join("claude.json")) {
            let run = claude_run(&text);
            let text = serde_json::to_string_pretty(&run).unwrap_or_default() + "\n";
            fs::write(to.join("claude.json"), text).map_err(|e| fail("claude.json", e))?;
        }
    }
    fs::write(out.join("README.txt"), README).map_err(|e| fail("README.txt", e))?;
    Ok(())
}

const README: &str = "\
Minutely's logs, collected to send with a problem report.

- app.log: what the app did (recordings, transcription, notes, downloads).
- checks.json: the setup checks.
- One folder per recent meeting: the recorder's log, the audio formats and timings
  (meta.json), whisper's messages, and how the Claude Code run went.

Nothing said in a meeting is here: no audio, transcript, bullets or notes. The logs
do show your Mac's username in file paths, your microphone's name and the names of
the apps the call audio came from.
";

/// The latest session folders, newest first.
fn latest(sessions: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(sessions)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
        .collect();
    dirs.sort();
    dirs.into_iter().rev().take(SESSIONS).collect()
}

/// whisper.log without its result lines (`[00:00:01.000 --> 00:00:03.000]  text`),
/// which sessions recorded before the CLI stopped logging them still have.
fn without_transcript(log: &str) -> String {
    let mut dropped = 0;
    let mut kept: String = log
        .lines()
        .filter(|l| {
            let result = l.trim_start().starts_with('[') && l.contains("-->");
            dropped += result as usize;
            !result
        })
        .map(|l| format!("{l}\n"))
        .collect();
    if dropped > 0 {
        kept.push_str(&format!("({dropped} transcript lines left out)\n"));
    }
    kept
}

/// claude.json without the notes: the run's details, and Claude Code's result only
/// for its error and timing fields (its text only when it's an error).
fn claude_run(text: &str) -> Value {
    let Ok(Value::Object(record)) = serde_json::from_str::<Value>(text) else {
        return Value::String("claude.json isn't valid JSON".into());
    };
    let mut kept = Map::new();
    for (key, value) in &record {
        match (key.as_str(), value) {
            ("output", Value::Object(output)) => {
                let mut result = Map::new();
                for field in CLAUDE_FIELDS {
                    if let Some(v) = output.get(field) {
                        result.insert(field.into(), v.clone());
                    }
                }
                if output.get("is_error") == Some(&Value::Bool(true)) {
                    if let Some(v) = output.get("result") {
                        result.insert("result".into(), v.clone());
                    }
                }
                kept.insert(key.clone(), Value::Object(result));
            }
            // Not JSON: Claude Code failed before it could answer. Its first line says why.
            ("output", Value::String(s)) => {
                let line: String = s.lines().next().unwrap_or("").chars().take(300).collect();
                kept.insert(key.clone(), Value::String(line));
            }
            ("output", _) => {}
            _ => {
                kept.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "the quarterly figures for the harbour project";
    const BULLET: &str = "ask about the harbour budget";

    /// A session as the app leaves it, with meeting text in every file that holds some.
    fn session(sessions: &Path, id: &str) -> PathBuf {
        let s = sessions.join(id);
        fs::create_dir_all(&s).unwrap();
        fs::write(s.join("transcript.txt"), format!("[00:00:01] Others: {SAID}\n")).unwrap();
        fs::write(s.join("me.json"), format!(r#"{{"transcription":[{{"text":"{SAID}"}}]}}"#)).unwrap();
        fs::write(s.join("others.json"), format!(r#"{{"transcription":[{{"text":"{SAID}"}}]}}"#)).unwrap();
        fs::write(s.join("bullets.md"), format!("- {BULLET}\n")).unwrap();
        fs::write(s.join("prompt.txt"), format!("Transcript:\n{SAID}\n{BULLET}\n")).unwrap();
        fs::write(s.join("notes.md"), format!("# Harbour\n\n- {SAID}\n")).unwrap();
        fs::write(s.join("me.wav"), SAID).unwrap();
        fs::write(s.join("meta.json"), r#"{"startedAt":"2026-12-15T10:00:00Z","tappedProcesses":["Microsoft Teams"]}"#).unwrap();
        fs::write(s.join("teams.jsonl"), "{\"t\":1,\"tile\":\"Priya Shah\"}\n").unwrap();
        fs::write(s.join("speakers.json"), format!(r#"{{"voices":[{{"clues":["{SAID}"]}}]}}"#)).unwrap();
        fs::write(s.join("recorder.log"), "[10:00:00] recording\n[10:30:00] stopping…\n").unwrap();
        fs::write(
            s.join("whisper.log"),
            format!(
                "whisper_init_from_file: loading model\n\n[00:00:00.000 --> 00:00:03.000]   {SAID}\n\
                 [00:00:03.000 --> 00:00:05.000]  {BULLET}\nwhisper_print_timings: total time = 100 ms\n"
            ),
        )
        .unwrap();
        let claude = serde_json::json!({
            "claude_version": "2.1.0",
            "exit_status": 0,
            "model_requested": "sonnet",
            "seconds": 40.5,
            "stderr": "",
            "template": "default",
            "output": {
                "type": "result",
                "is_error": false,
                "duration_ms": 40000,
                "num_turns": 1,
                "result": format!("# Harbour\n\n- {SAID}\n- {BULLET}"),
                "total_cost_usd": 0.12,
            },
        });
        fs::write(s.join("claude.json"), serde_json::to_string_pretty(&claude).unwrap()).unwrap();
        s
    }

    fn all_text(dir: &Path) -> String {
        let mut text = String::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                text += &all_text(&path);
            } else {
                text += &fs::read_to_string(&path).unwrap();
            }
        }
        text
    }

    #[test]
    fn nothing_said_in_a_meeting_is_collected() {
        let root = tempfile::tempdir().unwrap();
        let sessions = root.path().join("sessions");
        session(&sessions, "2026-12-15_100000");
        let logs = root.path().join("Logs");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("app.log"), "2026-12-15 10:00:00 minutely 0.1.0 starting\n").unwrap();
        let out = root.path().join("out");

        collect(&out, &sessions, &logs, &serde_json::json!([])).unwrap();

        let text = all_text(&out);
        assert!(!text.contains(SAID), "transcript text was collected");
        assert!(!text.contains(BULLET), "bullet text was collected");
        assert!(!text.contains("Harbour"), "notes were collected");
        // What is collected.
        let s = out.join("2026-12-15_100000");
        assert!(s.join("recorder.log").is_file() && s.join("meta.json").is_file());
        assert!(fs::read_to_string(s.join("whisper.log")).unwrap().contains("whisper_print_timings"));
        assert!(fs::read_to_string(s.join("whisper.log")).unwrap().contains("2 transcript lines left out"));
        let claude: Value = serde_json::from_str(&fs::read_to_string(s.join("claude.json")).unwrap()).unwrap();
        assert_eq!(claude["exit_status"], 0);
        assert_eq!(claude["output"]["num_turns"], 1);
        assert!(out.join("app.log").is_file() && out.join("checks.json").is_file());
        for name in ["transcript.txt", "me.json", "others.json", "bullets.md", "prompt.txt", "notes.md", "me.wav", "teams.jsonl", "speakers.json"] {
            assert!(!s.join(name).exists(), "{name} was collected");
        }
    }

    #[test]
    fn an_error_from_claude_keeps_its_message() {
        let run = claude_run(r#"{"exit_status":1,"output":{"is_error":true,"result":"Not logged in"}}"#);
        assert_eq!(run["output"]["result"], "Not logged in");
    }

    #[test]
    fn only_the_latest_sessions() {
        let root = tempfile::tempdir().unwrap();
        for day in 10..18 {
            session(root.path(), &format!("2026-12-{day}_090000"));
        }
        let names: Vec<String> =
            latest(root.path()).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), SESSIONS);
        assert_eq!(names[0], "2026-12-17_090000");
    }
}
