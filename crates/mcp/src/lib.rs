//! What the MCP tools do, as plain functions over a [`Store`] and the search
//! index, so they can be tested without MCP. `main.rs` only wraps them.
//!
//! Everything here reads. The one thing written is the search index, which is
//! a disposable copy of the files: it's brought up to date before a search.
//!
//! Results are markdown text for Claude to read, not JSON.

use std::collections::HashMap;
use std::path::Path;

use store::{Field, Index, Meeting, Status, Store};

/// A long transcript comes in parts of about this many characters (roughly
/// 12k tokens), so one answer never floods Claude's context or hits a client's
/// limit on tool output.
pub const PART_CHARS: usize = 48_000;

pub const MAX_LIST: usize = 200;
pub const MAX_SEARCH: usize = 50;

/// Names shown on a meeting's line before "+N".
const LINE_PEOPLE: usize = 3;
/// Names `get_meeting` lists before "and N more".
const MAX_INVITED: usize = 40;

/// `list_meetings`: meetings started between two dates (inclusive), newest
/// first; with `attendee`, only the calendar meetings someone of that name was
/// invited to (or organized). Part of a name is enough; case and accents don't matter.
pub fn list_meetings(
    store: &Store,
    from: Option<&str>,
    to: Option<&str>,
    attendee: Option<&str>,
    limit: Option<usize>,
) -> Result<String, String> {
    let who = attendee.map(store::event::fold).map(|w| w.split_whitespace().collect::<Vec<_>>().join(" "));
    let who = who.filter(|w| !w.is_empty());
    let from = from.map(date).transpose()?;
    let to = to.map(date).transpose()?;
    if let (Some(f), Some(t)) = (from, to) {
        if f > t {
            return Err(format!("`from` ({f}) is after `to` ({t})."));
        }
    }
    let limit = limit.unwrap_or(50).clamp(1, MAX_LIST);
    let meetings: Vec<Meeting> = store
        .list()
        .into_iter()
        .filter(|m| {
            let day = local_day(m);
            from.is_none_or(|f| day >= f) && to.is_none_or(|t| day <= t)
        })
        .filter(|m| who.as_ref().is_none_or(|w| m.people.iter().any(|p| store::event::fold(p).contains(w.as_str()))))
        .collect();

    let range = match (from, to) {
        (Some(f), Some(t)) if f == t => format!(" on {f}"),
        (Some(f), Some(t)) => format!(" from {f} to {t}"),
        (Some(f), None) => format!(" since {f}"),
        (None, Some(t)) => format!(" up to {t}"),
        (None, None) => String::new(),
    };
    let range = match attendee.filter(|_| who.is_some()) {
        Some(a) => format!(" with \"{}\"{range}", a.trim()),
        None => range,
    };
    if meetings.is_empty() {
        let hint = if who.is_some() {
            " Only calendar meetings know who was invited; search_meetings finds a name said in the notes or transcript."
        } else {
            ""
        };
        return Ok(format!("No meetings{range}.{hint}"));
    }
    let mut out = format!("{} meeting{}{range}, newest first:\n\n", meetings.len(), plural(meetings.len()));
    for m in meetings.iter().take(limit) {
        out.push_str(&format!("- {}\n", line(store, m)));
    }
    if meetings.len() > limit {
        out.push_str(&format!(
            "\nShowing the newest {limit}. Narrow the dates, or raise `limit` (up to {MAX_LIST}), to see the rest.\n"
        ));
    }
    Ok(out)
}

/// `search_meetings`: meetings matching the words, most relevant first. When no
/// meeting has every word, falls back to meetings with any of them, and says so.
pub fn search_meetings(store: &Store, index_path: &Path, query: &str, limit: Option<usize>) -> Result<String, String> {
    let limit = limit.unwrap_or(10).clamp(1, MAX_SEARCH);
    let mut index = Index::open(index_path)?;
    if let Err(e) = index.reconcile(store) {
        // Search what's there rather than nothing.
        eprintln!("minutely-mcp: {e}");
    }
    let mut hits = index.search(query)?;
    let mut note = "";
    if hits.is_empty() && query.split_whitespace().count() > 1 {
        hits = index.search_any(query)?;
        if !hits.is_empty() {
            note = "No meeting had all the words; these have some of them.\n\n";
        }
    }
    if hits.is_empty() {
        return Ok(format!(
            "No meetings match \"{query}\". Try fewer or different keywords, or list_meetings for a date range."
        ));
    }

    let meetings: HashMap<String, Meeting> = store.list().into_iter().map(|m| (m.id.clone(), m)).collect();
    let total = hits.len();
    let mut out = format!(
        "{note}{total} meeting{} \"{query}\", most relevant first:\n\n",
        if total == 1 { " matches" } else { "s match" }
    );
    for (n, hit) in hits.iter().take(limit).enumerate() {
        let Some(m) = meetings.get(&hit.id) else { continue };
        out.push_str(&format!("{}. {}\n", n + 1, line(store, m)));
        let place = match hit.field {
            Field::Title => "the title",
            Field::People => "the people invited",
            Field::Notes => "the notes",
            Field::Bullets => "the user's own bullets",
            Field::Transcript => "the transcript",
        };
        match &hit.snippet {
            Some(s) => out.push_str(&format!("   In {place}: {}\n", bold(s))),
            None => out.push_str(&format!("   Matched {place}.\n")),
        }
    }
    if total > limit {
        out.push_str(&format!("\nShowing the top {limit} of {total}. Raise `limit` (up to {MAX_SEARCH}) for more.\n"));
    }
    Ok(out)
}

/// `get_meeting`: one meeting's notes and bullets, and its transcript when asked
/// for. Parts of a long transcript after the first come on their own.
pub fn get_meeting(store: &Store, id: &str, include_transcript: bool, transcript_part: Option<usize>) -> Result<String, String> {
    let c = store.contents(id.trim()).map_err(|_| {
        format!("No meeting with the id \"{id}\". Ids look like 2026-12-15_091408; list_meetings and search_meetings give them.")
    })?;
    let m = &c.meeting;
    let part = transcript_part.unwrap_or(1);
    let parts = c.transcript.as_deref().map(split_parts).unwrap_or_default();
    let include_transcript = include_transcript || transcript_part.is_some();

    if part > 1 {
        let Some(text) = parts.get(part - 1) else {
            return Err(format!("The transcript has {} part{}.", parts.len(), plural(parts.len())));
        };
        return Ok(format!(
            "Transcript of \"{}\" ({}), part {part} of {}:\n\n{text}\n{}",
            title(m),
            when(m),
            parts.len(),
            next_part(id, part, parts.len())
        ));
    }

    let mut out = format!("# {}\n\n", title(m));
    out.push_str(&format!("- When: {}", when(m)));
    if let Some(d) = duration(store, m) {
        out.push_str(&format!(", {d}"));
    }
    out.push_str(&format!("\n- Id: {}\n", m.id));
    if let Some(e) = &c.event {
        let mut kind = if e.teams { "Teams meeting" } else { "calendar meeting" }.to_string();
        if e.title != title(m) {
            kind = format!("{kind} \"{}\"", e.title);
        }
        out.push_str(&format!("- From the {kind}\n"));
        if let Some(o) = &e.organizer {
            out.push_str(&format!("- Organizer: {o}\n"));
        }
        if !e.invited.is_empty() || e.unnamed > 0 {
            let mut names = e.invited.iter().take(MAX_INVITED).cloned().collect::<Vec<_>>().join(", ");
            let more = e.invited.len().saturating_sub(MAX_INVITED);
            if more > 0 {
                names.push_str(&format!(" and {more} more"));
            }
            if e.unnamed > 0 {
                let unnamed = format!("{} without a name", e.unnamed);
                names = if names.is_empty() { unnamed } else { format!("{names}, plus {unnamed}") };
            }
            out.push_str(&format!("- Also invited: {names}\n"));
        }
    }
    if let Some(f) = &c.file_name {
        out.push_str(&format!("- Meeting file: {f}\n"));
    }

    out.push_str("\n## Notes\n\n");
    match c.notes.as_deref().map(without_title) {
        Some(n) if !n.trim().is_empty() => out.push_str(n.trim()),
        _ => out.push_str(match m.status {
            Status::Empty => "None: nothing was heard in this recording.",
            Status::NoTranscript => "None: this meeting hasn't been transcribed.",
            _ => "None: notes weren't written for this meeting. The transcript has what was said.",
        }),
    }
    out.push('\n');

    if let Some(b) = &c.bullets {
        out.push_str("\n## The user's own bullets\n\nWritten by the user during the meeting (times are into the recording).\n\n");
        out.push_str(b.trim());
        out.push('\n');
    }

    out.push_str("\n## Transcript\n\n");
    match c.transcript.as_deref() {
        None => out.push_str("None.\n"),
        Some(t) if t.trim().is_empty() => out.push_str("Empty: nothing was heard.\n"),
        Some(t) if !include_transcript => {
            let words = t.split_whitespace().count();
            out.push_str(&format!(
                "Not included (about {words} words). Call get_meeting with include_transcript: true to read it.\n"
            ));
        }
        Some(_) => {
            out.push_str(
                "\"Me\" is the user. A name is that person's lines; \"Speaker N\" is one voice whose name isn't known; \
                 \"Others\" is anyone else on the call, not told apart.\n\n",
            );
            if parts.len() > 1 {
                out.push_str(&format!("Part 1 of {}.\n\n", parts.len()));
            }
            out.push_str(parts[0].trim());
            out.push('\n');
            out.push_str(&next_part(id, 1, parts.len()));
        }
    }
    Ok(out)
}

/// A YYYY-MM-DD date, checked.
fn date(s: &str) -> Result<&str, String> {
    let s = s.trim();
    let b = s.as_bytes();
    let ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if ok { Ok(s) } else { Err(format!("\"{s}\" isn't a date like 2026-12-15.")) }
}

/// The local day a meeting started: the session folder's name is local time.
fn local_day(m: &Meeting) -> &str {
    if is_stamp(&m.id) { &m.id[..10] } else { m.started_at.get(..10).unwrap_or(&m.started_at) }
}

fn is_stamp(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 17 && b[10] == b'_'
}

/// "2026-12-15 09:14", local time.
fn when(m: &Meeting) -> String {
    if is_stamp(&m.id) {
        format!("{} {}:{}", &m.id[..10], &m.id[11..13], &m.id[13..15])
    } else {
        m.id.clone()
    }
}

fn title(m: &Meeting) -> &str {
    m.title.as_deref().unwrap_or("Untitled meeting")
}

/// One meeting on one line: when, title, who, length, what it has, id.
fn line(store: &Store, m: &Meeting) -> String {
    let mut s = format!("{} · {}", when(m), title(m));
    if !m.people.is_empty() {
        let names = m.people.iter().take(LINE_PEOPLE).cloned().collect::<Vec<_>>().join(", ");
        let more = m.people.len().saturating_sub(LINE_PEOPLE);
        s.push_str(&format!(" · with {names}"));
        if more > 0 {
            s.push_str(&format!(" +{more}"));
        }
    }
    if let Some(d) = duration(store, m) {
        s.push_str(&format!(" · {d}"));
    }
    match m.status {
        Status::Ready => {}
        Status::NoNotes => s.push_str(" · no notes, transcript only"),
        Status::Empty => s.push_str(" · nothing was heard"),
        _ => s.push_str(" · not transcribed"),
    }
    s.push_str(&format!(" · id {}", m.id));
    s
}

/// The recording's length from `meta.json`: the longer of the two tracks.
fn duration(store: &Store, m: &Meeting) -> Option<String> {
    let meta = std::fs::read_to_string(store.sessions.join(&m.id).join("meta.json")).ok()?;
    let meta: serde_json::Value = serde_json::from_str(&meta).ok()?;
    let secs = ["me", "others"]
        .iter()
        .filter_map(|t| meta.get(t)?.get("durationSeconds")?.as_f64())
        .fold(0.0, f64::max);
    if secs <= 0.0 {
        return None;
    }
    let mins = (secs / 60.0).round() as u64;
    Some(if mins == 0 {
        "under a minute".into()
    } else if mins < 60 {
        format!("{mins} min")
    } else {
        format!("{} h {} min", mins / 60, mins % 60)
    })
}

/// The notes without their `# ` title line, which the answer has as its heading.
fn without_title(notes: &str) -> &str {
    match notes.strip_prefix("# ") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, body)| body),
        None => notes,
    }
}

/// The transcript in parts of about [`PART_CHARS`], split between lines.
fn split_parts(t: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for l in t.lines() {
        let current = parts.last_mut().unwrap();
        if !current.is_empty() && current.len() + l.len() > PART_CHARS {
            parts.push(String::new());
        }
        let current = parts.last_mut().unwrap();
        current.push_str(l);
        current.push('\n');
    }
    parts
}

fn next_part(id: &str, part: usize, parts: usize) -> String {
    if part < parts {
        format!(
            "\nThe transcript goes on: get_meeting with id \"{id}\" and transcript_part: {} for the next part.\n",
            part + 1
        )
    } else {
        String::new()
    }
}

/// The index marks matches with control characters; markdown bold reads better.
fn bold(snippet: &str) -> String {
    snippet.replace([store::index::MARK_START, store::index::MARK_END], "**")
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests;
