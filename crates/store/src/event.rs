//! A recording's calendar meeting: the session's `event.json`.
//!
//! The CLI's calendar lookup writes it (CalendarLookup.swift); the scratchpad's
//! Change and the viewer's Sync with calendar rewrite it. This reads the picked
//! event for showing and searching. Only names are read, never addresses: they
//! stay in the file.

use std::path::Path;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// The calendar event a meeting was recorded during.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub title: String,
    /// ISO 8601 with an offset.
    pub start: String,
    pub end: String,
    pub organizer: Option<String>,
    /// The others invited, by name, without the organizer. The user isn't in it.
    pub invited: Vec<String>,
    /// Invitees without a name (rooms, some outside guests).
    pub unnamed: usize,
    pub teams: bool,
    /// Picked by the user (Change or Sync), not by the lookup.
    pub by_you: bool,
}

/// What the CLI calls an event without a title (CalendarLookup.swift).
const UNTITLED: &str = "(no title)";

impl Event {
    /// Without a title of its own, an event never renames a meeting.
    pub fn untitled(&self) -> bool {
        self.title == UNTITLED
    }

    /// The organizer, then everyone invited.
    pub fn people(&self) -> Vec<String> {
        self.organizer.iter().chain(&self.invited).cloned().collect()
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct File {
    event: Option<RawEvent>,
    picked_by: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawEvent {
    title: String,
    start: String,
    end: String,
    organizer: Option<RawPerson>,
    attendees: Vec<RawPerson>,
    teams: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPerson {
    name: String,
}

pub fn file(session: &Path) -> std::path::PathBuf {
    session.join("event.json")
}

/// The session's calendar event, or None: no `event.json` (the calendar was off,
/// or it's from before milestone 5), no event picked, or "Not a calendar meeting".
pub fn read(session: &Path) -> Option<Event> {
    let text = std::fs::read_to_string(file(session)).ok()?;
    parse(&text)
}

pub fn parse(text: &str) -> Option<Event> {
    let file: File = serde_json::from_str(text).ok()?;
    let raw = file.event?;
    let title = tidy(&raw.title);
    if title.is_empty() {
        return None;
    }
    let organizer = raw.organizer.map(|p| tidy(&p.name)).filter(|n| !n.is_empty());
    let mut invited: Vec<String> = Vec::new();
    let mut unnamed = 0;
    for p in raw.attendees {
        let name = tidy(&p.name);
        if name.is_empty() {
            unnamed += 1;
        } else if Some(&name) != organizer.as_ref() && !invited.contains(&name) {
            invited.push(name);
        }
    }
    Some(Event {
        title,
        start: raw.start,
        end: raw.end,
        organizer,
        invited,
        unnamed,
        teams: raw.teams,
        by_you: file.picked_by.as_deref() == Some("you"),
    })
}

/// Writes `event.json` through a temporary file and a rename, so it's never half written.
pub fn write(session: &Path, document: &serde_json::Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(document).map_err(|e| e.to_string())? + "\n";
    let tmp = session.join(".event.json.tmp");
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, file(session))).map_err(|e| format!("can't save event.json: {e}"))
}

/// Lower case without accents, for matching names: "Zoë" and "zoe" are the same.
pub fn fold(s: &str) -> String {
    s.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const DOC: &str = r#"{
      "version": 1, "at": "2026-12-10T09:30:00+11:00", "picked_by": "calendar", "ambiguous": false,
      "event": {
        "title": "  Weekly   sync ", "start": "2026-12-10T09:30:00+11:00", "end": "2026-12-10T10:00:00+11:00",
        "organizer": {"name": "Priya Raman", "address": "priya@example.com"},
        "attendees": [
          {"name": "Priya Raman", "address": "priya@example.com"},
          {"name": "Jordan Lee", "address": "jordan@example.com"},
          {"name": "", "address": "room@example.com"},
          {"name": "Jordan Lee", "address": "jordan@example.com"}
        ],
        "teams": true, "all_day": false, "cancelled": false, "declined": false
      },
      "choices": []
    }"#;

    #[test]
    fn reads_names_never_addresses() {
        let e = parse(DOC).unwrap();
        assert_eq!(e.title, "Weekly sync");
        assert_eq!(e.organizer.as_deref(), Some("Priya Raman"));
        assert_eq!(e.invited, ["Jordan Lee"]);
        assert_eq!(e.unnamed, 1);
        assert!(e.teams && !e.by_you);
        assert_eq!(e.people(), ["Priya Raman", "Jordan Lee"]);
        assert!(!serde_json::to_string(&e).unwrap().contains('@'));
    }

    #[test]
    fn no_event_is_none() {
        assert_eq!(parse(r#"{"version":1,"event":null,"picked_by":"you","choices":[]}"#), None);
        assert_eq!(parse(r#"{"version":1,"event":null,"error":"Microsoft 365 isn't connected"}"#), None);
        assert_eq!(parse("not json"), None);
        let picked = DOC.replace(r#""picked_by": "calendar""#, r#""picked_by": "you""#);
        assert!(parse(&picked).unwrap().by_you);
    }

    #[test]
    fn folds_case_and_accents() {
        assert_eq!(fold("Zoë Ångström"), "zoe angstrom");
    }
}
