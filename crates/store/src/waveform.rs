//! A meeting's waveform (milestone 8): the session's `waveform.json`, written by
//! the `notes` CLI when the meeting is transcribed, with each bar's voice put to
//! what the transcript calls it now, from `speakers.json`. So a voice named in
//! Who's who after the waveform was made shows under its name.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "waveform.json";

/// What the viewer draws.
#[derive(Serialize, Debug, PartialEq)]
pub struct Waveform {
    /// How long the meeting is.
    pub seconds: f64,
    pub bars: Vec<Bar>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Bar {
    /// 0–1; 0 when nobody was talking.
    pub level: f64,
    /// `Me`, `Others`, or a voice's name or `Speaker N`, as in the transcript.
    /// None when nobody was talking.
    pub speaker: Option<String>,
}

#[derive(Deserialize)]
struct File {
    seconds: f64,
    bars: Vec<FileBar>,
}

#[derive(Deserialize)]
struct FileBar {
    level: f64,
    speaker: Option<String>,
    voice: Option<u32>,
}

#[derive(Deserialize)]
struct Voices {
    voices: Vec<Voice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Voice {
    id: u32,
    name: Option<String>,
    same_as: Option<u32>,
}

/// The session's waveform, or None when it has none (from before milestone 8, or
/// its audio was empty).
pub fn read(session: &Path) -> Option<Waveform> {
    let file: File = serde_json::from_str(&std::fs::read_to_string(session.join(FILE)).ok()?).ok()?;
    let voices: Option<Voices> =
        std::fs::read_to_string(session.join("speakers.json")).ok().and_then(|s| serde_json::from_str(&s).ok());
    let labels = voices.map(|v| labels(&v.voices)).unwrap_or_default();
    let bars = file
        .bars
        .into_iter()
        .map(|b| Bar {
            level: b.level.clamp(0.0, 1.0),
            speaker: match b.speaker.as_deref() {
                Some("me") => Some("Me".to_string()),
                Some("others") => Some(b.voice.and_then(|v| labels.get(&v).cloned()).unwrap_or_else(|| "Others".to_string())),
                _ => None,
            },
        })
        .collect();
    Some(Waveform { seconds: file.seconds, bars })
}

/// What the transcript calls each voice: its person's name, else `Speaker N`
/// (`Voices.label(of:)` in the CLI). A voice that's the same person as another
/// goes by that one.
fn labels(voices: &[Voice]) -> HashMap<u32, String> {
    let by_id: HashMap<u32, &Voice> = voices.iter().map(|v| (v.id, v)).collect();
    voices
        .iter()
        .map(|v| {
            let mut person = v;
            for _ in voices {
                match person.same_as.and_then(|id| by_id.get(&id)) {
                    Some(next) => person = next,
                    None => break,
                }
            }
            (v.id, person.name.clone().unwrap_or_else(|| format!("Speaker {}", person.id)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(level: f64, speaker: Option<&str>) -> Bar {
        Bar { level, speaker: speaker.map(str::to_string) }
    }

    #[test]
    fn voices_go_by_what_the_transcript_calls_them() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            r#"{"version":1,"seconds":12.5,"bars":[{"level":0.5,"speaker":"me"},{"level":0},
               {"level":1,"speaker":"others","voice":1},{"level":0.3,"speaker":"others","voice":2},
               {"level":0.2,"speaker":"others","voice":3},{"level":0.4,"speaker":"others"},
               {"level":0.4,"speaker":"others","voice":9},{"level":2,"speaker":"me"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("speakers.json"),
            r#"{"voices":[{"id":1,"name":"Dana Reyes","turns":[]},{"id":2,"turns":[]},{"id":3,"sameAs":1,"turns":[]}]}"#,
        )
        .unwrap();
        let w = read(dir.path()).unwrap();
        assert_eq!(w.seconds, 12.5);
        assert_eq!(
            w.bars,
            vec![
                bar(0.5, Some("Me")),
                bar(0.0, None),
                bar(1.0, Some("Dana Reyes")),
                bar(0.3, Some("Speaker 2")),
                bar(0.2, Some("Dana Reyes")),
                bar(0.4, Some("Others")),
                bar(0.4, Some("Others")),
                bar(1.0, Some("Me")),
            ]
        );
    }

    #[test]
    fn without_voices_the_other_side_is_others() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"seconds":1,"bars":[{"level":0.5,"speaker":"others","voice":1}]}"#).unwrap();
        assert_eq!(read(dir.path()).unwrap().bars, vec![bar(0.5, Some("Others"))]);
    }

    #[test]
    fn none_without_a_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert_eq!(read(dir.path()), None);
    }

    #[test]
    fn a_circle_of_same_as_ends() {
        let v = vec![
            Voice { id: 1, name: None, same_as: Some(2) },
            Voice { id: 2, name: None, same_as: Some(1) },
        ];
        assert_eq!(labels(&v).len(), 2);
    }
}
