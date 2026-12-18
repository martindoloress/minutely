//! The who's-who tab: the voices heard on the other side of a call, and who you
//! say they are. The `notes` CLI works them out and saves the picks (`notes
//! voices`, `notes name`); this passes them on, and cuts the clip to listen to.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::meetings::{busy, changed, store};
use crate::recorder::sidecar;

/// The longest clip handed to the page.
const MAX_CLIP_SECONDS: f64 = 5.0;

/// The meeting's voices as `notes voices --json` has them, or None when they weren't told apart.
#[tauri::command]
pub async fn meeting_voices(id: String) -> Result<Option<Value>, String> {
    let session = store().session(&id)?;
    if !session.join("speakers.json").exists() {
        return Ok(None);
    }
    blocking(move || notes("voices", &session, None).map(Some)).await
}

/// Saves who the voices are and puts the names in the transcript. The page then
/// offers to write the notes again.
#[tauri::command]
pub async fn name_voices(app: AppHandle, id: String, picks: Value) -> Result<(), String> {
    let session = store().session(&id)?;
    if let Some(why) = busy(&app, &session) {
        return Err(format!("Can't save the names yet. {why}"));
    }
    blocking(move || notes("name", &session, Some(json!({ "picks": picks }).to_string()))).await?;
    changed(&app);
    Ok(())
}

/// A few seconds of the other side, as a WAV file for the page to play.
#[tauri::command]
pub async fn voice_clip(id: String, start: f64, end: f64) -> Result<tauri::ipc::Response, String> {
    let wav = store().session(&id)?.join("others.wav");
    blocking(move || clip(&wav, start, end).map_err(|e| format!("Can't play this voice: {e}"))).await.map(tauri::ipc::Response::new)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Runs `notes <command> <session> --json`, with `input` on stdin so names stay out
/// of the process list.
pub fn notes(command: &str, session: &Path, input: Option<String>) -> Result<Value, String> {
    let mut child = Command::new(sidecar()?)
        .arg(command)
        .arg(session)
        .arg("--json")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("can't run notes {command}: {e}"))?;
    if let Some(input) = input {
        child.stdin.take().expect("piped stdin").write_all(input.as_bytes()).map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    let reply: Value = serde_json::from_str(last).map_err(|_| format!("notes {command} exited with {}", output.status))?;
    if reply["ok"].as_bool() != Some(true) {
        return Err(reply["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("notes {command} failed")));
    }
    Ok(reply)
}

/// Seconds `start` to `end` of a PCM WAV file, as one of its own.
fn clip(wav: &Path, start: f64, end: f64) -> std::io::Result<Vec<u8>> {
    let bad = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, why);
    let mut file = File::open(wav)?;
    let mut riff = [0; 12];
    file.read_exact(&mut riff)?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return Err(bad("not a WAV file"));
    }
    // The header has other parts too, so look for the two that matter.
    let mut format: Option<[u8; 16]> = None;
    let size = loop {
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        let size = u32::from_le_bytes(head[4..].try_into().unwrap());
        match &head[..4] {
            b"data" => break size as u64,
            b"fmt " if size >= 16 => {
                let mut f = [0; 16];
                file.read_exact(&mut f)?;
                format = Some(f);
                file.seek(SeekFrom::Current((size - 16 + size % 2) as i64))?;
            }
            _ => {
                file.seek(SeekFrom::Current(size as i64 + (size % 2) as i64))?;
            }
        }
    };
    let format = format.ok_or_else(|| bad("no format"))?;
    let rate = u32::from_le_bytes(format[4..8].try_into().unwrap()) as f64;
    let frame = u16::from_le_bytes(format[12..14].try_into().unwrap()) as u64;
    let at = |seconds: f64| ((seconds.max(0.0) * rate) as u64 * frame).min(size);
    let (from, to) = (at(start), at(end.min(start + MAX_CLIP_SECONDS)));
    if to <= from {
        return Err(bad("nothing there"));
    }
    file.seek(SeekFrom::Current(from as i64))?;
    let mut samples = Vec::new();
    file.take(to - from).read_to_end(&mut samples)?;

    let mut out = Vec::with_capacity(44 + samples.len());
    out.extend(b"RIFF");
    out.extend((36 + samples.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(format);
    out.extend(b"data");
    out.extend((samples.len() as u32).to_le_bytes());
    out.extend(samples);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16 kHz, 16-bit mono, each sample its own number, with the padding chunk the recorder's files have.
    fn wav(seconds: u32) -> Vec<u8> {
        let samples: Vec<u8> = (0..seconds * 16_000).flat_map(|i| (i as u16).to_le_bytes()).collect();
        let mut w = b"RIFF\0\0\0\0WAVE".to_vec();
        w.extend(b"fmt \x10\0\0\0\x01\0\x01\0");
        w.extend(16_000u32.to_le_bytes());
        w.extend(32_000u32.to_le_bytes());
        w.extend(b"\x02\0\x10\0FLLR\x05\0\0\0......data");
        w.extend((samples.len() as u32).to_le_bytes());
        w.extend(samples);
        w
    }

    #[test]
    fn cuts_a_clip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("others.wav");
        std::fs::write(&file, wav(10)).unwrap();
        let c = clip(&file, 1.0, 3.0).unwrap();
        assert_eq!(c.len(), 44 + 2 * 32_000);
        assert_eq!(&c[44..46], &16_000u16.to_le_bytes());
        assert_eq!(clip(&file, 0.0, 10.0).unwrap().len(), 44 + 5 * 32_000); // never more than 5 seconds
        assert_eq!(clip(&file, 9.0, 20.0).unwrap().len(), 44 + 32_000);
        assert!(clip(&file, 12.0, 14.0).is_err());
        std::fs::write(&file, b"not audio at all").unwrap();
        assert!(clip(&file, 0.0, 1.0).is_err());
    }
}
