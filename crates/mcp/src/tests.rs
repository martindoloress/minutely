use super::*;
use std::fs;

struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { notes: dir.path().join("notes"), sessions: dir.path().join("sessions") };
        fs::create_dir_all(&store.notes).unwrap();
        fs::create_dir_all(&store.sessions).unwrap();
        Fixture { dir, store }
    }

    fn index(&self) -> std::path::PathBuf {
        self.dir.path().join("index.sqlite")
    }

    /// A made-up session: a transcript, notes when given a title, a length in meta.json.
    fn meeting(&self, id: &str, title: Option<&str>, notes: &str, transcript: &str, seconds: f64) {
        let session = self.store.sessions.join(id);
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("transcript.txt"), transcript).unwrap();
        fs::write(
            session.join("meta.json"),
            format!(r#"{{"me": {{"durationSeconds": {seconds}}}, "others": {{"durationSeconds": 0}}}}"#),
        )
        .unwrap();
        if let Some(title) = title {
            let file = self.store.notes.join(format!("{} {}{} {title}.md", &id[..10], &id[11..13], &id[13..15]));
            fs::write(
                &file,
                format!(
                    "---\nsession: \"{}\"\n---\n\n# {title}\n\n{notes}\n\n---\n\n## Transcript\n\n{transcript}\n",
                    session.display()
                ),
            )
            .unwrap();
        }
    }

    fn standard() -> Fixture {
        let f = Fixture::new();
        f.meeting("2026-12-01_093000", Some("Pricing review"), "## Decisions\n- Prices go up in March", "[00:00:01] Me: pricing", 1830.0);
        f.meeting("2026-12-10_140000", Some("Zeppelin launch"), "## Decisions\n- The zeppelin launches Friday", "[00:00:01] Others: zeppelin", 4000.0);
        f.meeting("2026-12-15_091408", None, "", "[00:00:01] Others: the budget is approved", 20.0);
        f
    }
}

#[test]
fn lists_by_date_range_newest_first() {
    let f = Fixture::standard();
    let all = list_meetings(&f.store, None, None, None, None).unwrap();
    assert!(all.starts_with("3 meetings, newest first:"), "{all}");
    let at = |s: &str| all.find(s).unwrap_or_else(|| panic!("{s} not in {all}"));
    assert!(at("2026-12-15 09:14") < at("2026-12-10 14:00") && at("2026-12-10 14:00") < at("2026-12-01 09:30"));
    assert!(all.contains("- 2026-12-01 09:30 · Pricing review · 31 min · id 2026-12-01_093000"));
    assert!(all.contains("Zeppelin launch · 1 h 7 min"));
    assert!(all.contains("Untitled meeting · under a minute · no notes, transcript only"));

    let some = list_meetings(&f.store, Some("2026-12-02"), Some("2026-12-10"), None, None).unwrap();
    assert!(some.starts_with("1 meeting from 2026-12-02 to 2026-12-10"), "{some}");
    assert!(some.contains("Zeppelin"));

    let day = list_meetings(&f.store, Some("2026-12-15"), Some("2026-12-15"), None, None).unwrap();
    assert!(day.starts_with("1 meeting on 2026-12-15"), "{day}");

    assert_eq!(list_meetings(&f.store, Some("2027-01-01"), None, None, None).unwrap(), "No meetings since 2027-01-01.");

    let one = list_meetings(&f.store, None, None, None, Some(1)).unwrap();
    assert!(one.contains("Showing the newest 1"), "{one}");
    assert!(!one.contains("Pricing"));
}

#[test]
fn refuses_bad_dates() {
    let f = Fixture::standard();
    assert!(list_meetings(&f.store, Some("last week"), None, None, None).is_err());
    assert!(list_meetings(&f.store, Some("2026-1-5"), None, None, None).is_err());
    assert!(list_meetings(&f.store, Some("2026-12-10"), Some("2026-12-01"), None, None).is_err());
}

#[test]
fn searches_with_snippets() {
    let f = Fixture::standard();
    let r = search_meetings(&f.store, &f.index(), "zeppelin friday", None).unwrap();
    assert!(r.starts_with("1 meeting matches \"zeppelin friday\""), "{r}");
    assert!(r.contains("1. 2026-12-10 14:00 · Zeppelin launch"));
    assert!(r.contains("In the notes: "), "{r}");
    assert!(r.contains("**zeppelin**") || r.contains("**Zeppelin**"), "{r}");

    // A meeting without notes is found through its transcript.
    let r = search_meetings(&f.store, &f.index(), "budget", None).unwrap();
    assert!(r.contains("In the transcript: ") && r.contains("id 2026-12-15_091408"), "{r}");
}

#[test]
fn falls_back_to_any_word_and_says_so() {
    let f = Fixture::standard();
    let r = search_meetings(&f.store, &f.index(), "what did we decide about the zeppelin", None).unwrap();
    assert!(r.starts_with("No meeting had all the words"), "{r}");
    assert!(r.contains("Zeppelin launch"));

    let r = search_meetings(&f.store, &f.index(), "walrus", None).unwrap();
    assert!(r.starts_with("No meetings match"), "{r}");
}

#[test]
fn search_sees_new_meetings_without_the_app() {
    let f = Fixture::standard();
    search_meetings(&f.store, &f.index(), "pricing", None).unwrap();
    f.meeting("2026-12-16_100000", Some("Walrus sync"), "- walruses", "[00:00:01] Me: walrus", 60.0);
    let r = search_meetings(&f.store, &f.index(), "walrus", None).unwrap();
    assert!(r.contains("Walrus sync"), "{r}");
}

#[test]
fn gets_notes_without_the_transcript_by_default() {
    let f = Fixture::standard();
    fs::write(f.store.sessions.join("2026-12-10_140000").join("bullets.md"), "- [02:10] ask about the hangar\n").unwrap();
    let r = get_meeting(&f.store, "2026-12-10_140000", false, None).unwrap();
    assert!(r.starts_with("# Zeppelin launch\n\n- When: 2026-12-10 14:00, 1 h 7 min\n- Id: 2026-12-10_140000\n- Meeting file: 2026-12-10 1400 Zeppelin launch.md\n"), "{r}");
    assert!(r.contains("## Notes\n\n## Decisions\n- The zeppelin launches Friday\n"), "{r}");
    assert!(!r.contains("# Zeppelin launch\n\n## Decisions"), "title only once");
    assert!(r.contains("## The user's own bullets") && r.contains("ask about the hangar"));
    assert!(r.contains("Not included (about 3 words)"), "{r}");
    assert!(!r.contains("Others: zeppelin"));

    let r = get_meeting(&f.store, "2026-12-10_140000", true, None).unwrap();
    assert!(r.contains("[00:00:01] Others: zeppelin"), "{r}");
    assert!(r.contains("\"Speaker N\" is one voice whose name isn't known"), "{r}");
    assert!(!r.contains("Part 1"));
}

#[test]
fn says_when_there_are_no_notes() {
    let f = Fixture::standard();
    let r = get_meeting(&f.store, "2026-12-15_091408", false, None).unwrap();
    assert!(r.starts_with("# Untitled meeting"), "{r}");
    assert!(r.contains("notes weren't written"), "{r}");
    assert!(!r.contains("bullets"));
}

#[test]
fn long_transcripts_come_in_parts() {
    let f = Fixture::new();
    let line = "[00:00:01] Others: ".to_string() + &"word ".repeat(20) + "\n";
    let transcript = line.repeat(PART_CHARS * 2 / line.len() + 10);
    f.meeting("2026-12-10_140000", Some("Long one"), "- long", &transcript, 7200.0);

    let first = get_meeting(&f.store, "2026-12-10_140000", true, None).unwrap();
    assert!(first.contains("Part 1 of 3."), "{}", &first[..400]);
    assert!(first.contains("transcript_part: 2"));
    assert!(first.len() < PART_CHARS + 2_000);

    let second = get_meeting(&f.store, "2026-12-10_140000", false, Some(2)).unwrap();
    assert!(second.starts_with("Transcript of \"Long one\" (2026-12-10 14:00), part 2 of 3:"));
    assert!(!second.contains("## Notes"));
    assert!(second.contains("transcript_part: 3"));

    let last = get_meeting(&f.store, "2026-12-10_140000", false, Some(3)).unwrap();
    assert!(!last.contains("transcript_part"));
    // Nothing lost or doubled.
    let body = |s: &str| s.lines().filter(|l| l.starts_with("[00:")).count();
    assert_eq!(body(&first) + body(&second) + body(&last), transcript.lines().count());

    assert!(get_meeting(&f.store, "2026-12-10_140000", false, Some(4)).is_err());
}

#[test]
fn refuses_unknown_and_unsafe_ids() {
    let f = Fixture::standard();
    for id in ["2026-01-01_000000", "", "..", "../sessions", "2026-12-10_140000/../..", "/etc"] {
        let e = get_meeting(&f.store, id, true, None).unwrap_err();
        assert!(e.starts_with("No meeting with the id"), "{id}: {e}");
    }
}

/// A made-up calendar event for a session: the organizer, then the others invited.
fn event(f: &Fixture, id: &str, title: &str, organizer: &str, others: &[&str]) {
    let person = |n: &str| format!(r#"{{"name": "{n}", "address": "{}@example.com"}}"#, n.to_lowercase().replace(' ', "."));
    let attendees: Vec<String> = std::iter::once(organizer).chain(others.iter().copied()).map(person).collect();
    let doc = format!(
        r#"{{"version": 1, "picked_by": "calendar", "ambiguous": false, "choices": [],
            "event": {{"title": "{title}", "start": "", "end": "", "organizer": {}, "attendees": [{}], "teams": true}}}}"#,
        person(organizer),
        attendees.join(", ")
    );
    fs::write(f.store.sessions.join(id).join("event.json"), doc).unwrap();
}

#[test]
fn lists_meetings_with_someone() {
    let f = Fixture::standard();
    event(&f, "2026-12-01_093000", "Pricing review", "Zoë Fischer", &["Sam Ito", "Ana Duarte", "Lee Park", "Kim Roe"]);
    event(&f, "2026-12-15_091408", "1:1 Sam / Me", "Sam Ito", &[]);

    let all = list_meetings(&f.store, None, None, None, None).unwrap();
    assert!(all.contains("Pricing review · with Zoë Fischer, Sam Ito, Ana Duarte +2 · 31 min"), "{all}");
    // No notes yet: the event titles it.
    assert!(all.contains("2026-12-15 09:14 · 1:1 Sam / Me · with Sam Ito ·"), "{all}");

    let sam = list_meetings(&f.store, None, None, Some("sam"), None).unwrap();
    assert!(sam.starts_with("2 meetings with \"sam\", newest first:"), "{sam}");
    let zoe = list_meetings(&f.store, None, None, Some(" ZOE  fischer "), None).unwrap();
    assert!(zoe.starts_with("1 meeting with \"ZOE  fischer\"") && zoe.contains("Pricing review"), "{zoe}");
    let none = list_meetings(&f.store, Some("2026-12-10"), None, Some("Zoë"), None).unwrap();
    assert!(none.starts_with("No meetings with \"Zoë\" since 2026-12-10. Only calendar meetings"), "{none}");
    // Blank is no filter.
    assert!(list_meetings(&f.store, None, None, Some(" "), None).unwrap().starts_with("3 meetings, newest first"));
}

#[test]
fn a_meeting_says_who_was_invited() {
    let f = Fixture::standard();
    event(&f, "2026-12-01_093000", "Q1 pricing", "Zoë Fischer", &["Sam Ito"]);
    let out = get_meeting(&f.store, "2026-12-01_093000", false, None).unwrap();
    assert!(out.contains("- From the Teams meeting \"Q1 pricing\"\n- Organizer: Zoë Fischer\n- Also invited: Sam Ito\n"), "{out}");
    assert!(!out.contains('@'), "never addresses: {out}");
    let plain = get_meeting(&f.store, "2026-12-10_140000", false, None).unwrap();
    assert!(!plain.contains("Organizer"), "{plain}");

    let found = search_meetings(&f.store, &f.index(), "sam", None).unwrap();
    assert!(found.contains("In the people invited: Zoë Fischer, **Sam** Ito"), "{found}");
}
