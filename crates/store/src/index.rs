//! The search index: SQLite with FTS5, one row per session.
//!
//! It holds nothing the files don't. [`Index::reconcile`] brings it in line
//! with them: it compares each session's files (path, modified time, size)
//! with what was indexed, re-indexes what changed and drops what's gone. A new
//! or deleted database is just "everything changed", so rebuilding is the same code.
//!
//! The calendar event (`event.json`) adds its people, so a colleague's name
//! finds the meetings they were invited to, and its title when the notes have
//! another one.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::Store;

/// Bump when the tables change: an older database is then rebuilt.
const SCHEMA: i32 = 2;

/// Marks around matches in a snippet. Control characters, so they can't be in the text.
pub const MARK_START: char = '\u{2}';
pub const MARK_END: char = '\u{3}';

const MAX_HITS: usize = 200;

pub struct Index {
    conn: Connection,
}

/// One search result. The rest of the meeting comes from [`Store::list`].
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub id: String,
    /// Where it matched, so the viewer can open on that tab.
    pub field: Field,
    /// A few words around the match, with matches between [`MARK_START`] and
    /// [`MARK_END`]. None when only the title matched.
    pub snippet: Option<String>,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Title,
    /// The calendar event's organizer and invitees.
    People,
    Notes,
    Bullets,
    Transcript,
}

impl Index {
    /// Opens the index, creating it if needed. A database that can't be used
    /// (corrupt, or from an older schema) is deleted and made again: it's only an index.
    pub fn open(path: &Path) -> Result<Index, String> {
        match Self::try_open(path) {
            Ok(index) => Ok(index),
            Err(e) => {
                eprintln!("minutely: rebuilding the search index ({e})");
                for suffix in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
                }
                Self::try_open(path).map_err(|e| format!("can't open the search index: {e}"))
            }
        }
    }

    fn try_open(path: &Path) -> rusqlite::Result<Index> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // WAL so the MCP server can read while the app writes.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != SCHEMA {
            conn.execute_batch(
                "DROP TABLE IF EXISTS search;
                 DROP TABLE IF EXISTS meetings;",
            )?;
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meetings (
                 rowid INTEGER PRIMARY KEY,
                 id TEXT NOT NULL UNIQUE,
                 sig TEXT NOT NULL
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
                 title, people, notes, bullets, transcript,
                 tokenize = 'porter unicode61 remove_diacritics 2'
             );",
        )?;
        conn.pragma_update(None, "user_version", SCHEMA)?;
        // Fails here, not on the first search, if the file is damaged.
        conn.query_row("SELECT count(*) FROM search", [], |r| r.get::<_, i64>(0))?;
        Ok(Index { conn })
    }

    /// Brings the index in line with the files. Returns how many meetings changed.
    pub fn reconcile(&mut self, store: &Store) -> Result<usize, String> {
        self.reconcile_inner(store).map_err(|e| format!("search index: {e}"))
    }

    fn reconcile_inner(&mut self, store: &Store) -> rusqlite::Result<usize> {
        let files = store.meeting_files();
        let ids = store.ids();
        let indexed: HashMap<String, String> = {
            let mut stmt = self.conn.prepare("SELECT id, sig FROM meetings")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        };
        let mut changed = 0;
        let tx = self.conn.transaction()?;
        for id in &ids {
            let session = store.sessions.join(id);
            let file = files.get(id);
            let sig = signature(&session, file.map(|f| f.as_path()));
            if indexed.get(id) == Some(&sig) {
                continue;
            }
            let content = file.and_then(|f| std::fs::read_to_string(f).ok());
            // Without its `# ` title, which has its own column.
            let notes = content.as_deref().map(crate::notes_of).unwrap_or_default();
            let notes = without_title(&notes);
            let meeting = store.meeting(id, file.map(|f| f.as_path()));
            let event = crate::event::read(&session);
            let mut title = meeting.title.unwrap_or_default();
            // Renamed, or the notes chose another: the event's title still finds it.
            if let Some(e) = event.as_ref().filter(|e| e.title != title) {
                title = format!("{title}\n{}", e.title);
            }
            let people = meeting.people.join(", ");
            let bullets = crate::bullets(&session).unwrap_or_default();
            let transcript = crate::transcript(&session, content.as_deref()).unwrap_or_default();

            let rowid: i64 = tx.query_row(
                "INSERT INTO meetings (id, sig) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET sig = excluded.sig
                 RETURNING rowid",
                params![id, sig],
                |r| r.get(0),
            )?;
            tx.execute("DELETE FROM search WHERE rowid = ?1", [rowid])?;
            tx.execute(
                "INSERT INTO search (rowid, title, people, notes, bullets, transcript) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![rowid, title, people, notes, bullets, transcript],
            )?;
            changed += 1;
        }
        let present: HashSet<&String> = ids.iter().collect();
        for id in indexed.keys().filter(|id| !present.contains(id)) {
            let rowid: Option<i64> =
                tx.query_row("SELECT rowid FROM meetings WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            if let Some(rowid) = rowid {
                tx.execute("DELETE FROM search WHERE rowid = ?1", [rowid])?;
                tx.execute("DELETE FROM meetings WHERE rowid = ?1", [rowid])?;
                changed += 1;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Meetings matching what was typed, most relevant first.
    pub fn search(&self, text: &str) -> Result<Vec<Hit>, String> {
        let Some(query) = fts_query(text) else { return Ok(Vec::new()) };
        self.search_inner(&query).map_err(|e| format!("search: {e}"))
    }

    /// Meetings matching any of the words, most relevant first: the fallback
    /// when no meeting has them all.
    pub fn search_any(&self, text: &str) -> Result<Vec<Hit>, String> {
        let Some(query) = fts_query_any(text) else { return Ok(Vec::new()) };
        self.search_inner(&query).map_err(|e| format!("search: {e}"))
    }

    fn search_inner(&self, query: &str) -> rusqlite::Result<Vec<Hit>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.id,
                    snippet(search, 2, ?2, ?3, '…', 14),
                    snippet(search, 1, ?2, ?3, '…', 14),
                    snippet(search, 3, ?2, ?3, '…', 14),
                    snippet(search, 4, ?2, ?3, '…', 14)
             FROM search JOIN meetings m ON m.rowid = search.rowid
             WHERE search MATCH ?1
             ORDER BY bm25(search, 10.0, 8.0, 5.0, 3.0, 1.0)
             LIMIT ?4",
        )?;
        let rows = stmt.query_map(
            params![query, MARK_START.to_string(), MARK_END.to_string(), MAX_HITS as i64],
            |r| {
                let id: String = r.get(0)?;
                let snippets = [
                    (Field::Notes, r.get::<_, String>(1)?),
                    (Field::People, r.get(2)?),
                    (Field::Bullets, r.get(3)?),
                    (Field::Transcript, r.get(4)?),
                ];
                let found = snippets.into_iter().find(|(_, s)| s.contains(MARK_START));
                Ok(match found {
                    Some((field, snippet)) => Hit { id, field, snippet: Some(tidy(&snippet)) },
                    None => Hit { id, field: Field::Title, snippet: None },
                })
            },
        )?;
        rows.collect()
    }
}

/// What the index knows about a session's files, to tell when they change.
fn signature(session: &Path, file: Option<&Path>) -> String {
    let stamp = |path: &Path| match std::fs::metadata(path) {
        Ok(m) => {
            let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
            format!("{}.{}:{}", modified.as_secs(), modified.subsec_nanos(), m.len())
        }
        Err(_) => "-".to_string(),
    };
    let file_part = match file {
        Some(f) => format!("{}={}", f.display(), stamp(f)),
        None => "-".to_string(),
    };
    format!(
        "{file_part}|{}|{}|{}",
        stamp(&session.join("transcript.txt")),
        stamp(&session.join("bullets.md")),
        stamp(&crate::event::file(session))
    )
}

/// What was typed, as an FTS5 query that can't be a syntax error: each word
/// quoted, all of them required, the last one a prefix so results come while
/// typing. None when there's nothing to search for.
pub fn fts_query(text: &str) -> Option<String> {
    let mut words: Vec<String> = text
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
        .collect();
    let last = words.last_mut()?;
    last.push('*');
    Some(words.join(" "))
}

/// Like [`fts_query`], but any one of the words is enough.
pub fn fts_query_any(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
        .collect();
    if words.is_empty() { None } else { Some(words.join(" OR ")) }
}

fn without_title(notes: &str) -> String {
    let mut lines: Vec<&str> = notes.lines().collect();
    if let Some(at) = lines.iter().position(|l| l.starts_with("# ")) {
        lines.remove(at);
    }
    lines.join("\n")
}

/// One line, without the Markdown that would read oddly out of context.
fn tidy(snippet: &str) -> String {
    let words: Vec<&str> = snippet
        .split_whitespace()
        .filter(|w| !matches!(*w, "#" | "##" | "###" | "-" | "*" | "---"))
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        db: std::path::PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { notes: dir.path().join("notes"), sessions: dir.path().join("sessions") };
        fs::create_dir_all(&store.notes).unwrap();
        fs::create_dir_all(&store.sessions).unwrap();
        let db = dir.path().join("index.sqlite");
        Fixture { _dir: dir, store, db }
    }

    /// A session with a transcript, and notes when given.
    fn meeting(store: &Store, id: &str, title: Option<&str>, notes: &str, transcript: &str) {
        let session = store.sessions.join(id);
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("transcript.txt"), transcript).unwrap();
        if let Some(title) = title {
            let file = store.notes.join(format!("{} {title}.md", &id[..10]));
            fs::write(
                &file,
                format!("---\nsession: \"{}\"\n---\n\n# {title}\n\n{notes}\n\n---\n\n## Transcript\n\n{transcript}\n", session.display()),
            )
            .unwrap();
        }
    }

    fn ids(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.id.as_str()).collect()
    }

    #[test]
    fn finds_meetings_by_each_part() {
        let f = fixture();
        meeting(&f.store, "2026-12-10_093000", Some("Funderswap review"), "- We decided to ship in March", "[00:00:01] Me: hello");
        meeting(&f.store, "2026-12-11_100000", None, "", "[00:00:01] Others: the budget is approved");
        fs::write(f.store.sessions.join("2026-12-11_100000").join("bullets.md"), "- [00:01] ask about hiring\n").unwrap();
        let mut index = Index::open(&f.db).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 2);

        let hits = index.search("funderswap").unwrap();
        assert_eq!(hits, vec![Hit { id: "2026-12-10_093000".into(), field: Field::Title, snippet: None }]);

        // Stemming, and the snippet marks the match.
        let hits = index.search("decide").unwrap();
        assert_eq!(ids(&hits), ["2026-12-10_093000"]);
        assert_eq!(hits[0].field, Field::Notes);
        assert!(hits[0].snippet.as_deref().unwrap().contains("\u{2}decided\u{3}"));

        // A meeting without notes is found by its transcript and bullets.
        assert_eq!(index.search("budget").unwrap()[0].field, Field::Transcript);
        assert_eq!(index.search("hiring").unwrap()[0].field, Field::Bullets);

        // The last word is a prefix; all words must match.
        assert_eq!(ids(&index.search("budg").unwrap()), ["2026-12-11_100000"]);
        assert!(index.search("budget march").unwrap().is_empty());

        // Any one word is enough for the fallback.
        let hits = index.search_any("budget march").unwrap();
        let mut any = ids(&hits);
        any.sort();
        assert_eq!(any, ["2026-12-10_093000", "2026-12-11_100000"]);
        assert!(index.search_any("zebra").unwrap().is_empty());
    }

    #[test]
    fn follows_edits_and_deletes() {
        let f = fixture();
        meeting(&f.store, "2026-12-10_093000", Some("Standup"), "- nothing new", "[00:00:01] Me: hi");
        let mut index = Index::open(&f.db).unwrap();
        index.reconcile(&f.store).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 0, "nothing changed");

        // Edited in an editor.
        let file = f.store.notes.join("2026-12-10 Standup.md");
        let content = fs::read_to_string(&file).unwrap().replace("nothing new", "the zeppelin launched");
        std::thread::sleep(Duration::from_millis(10));
        fs::write(&file, content).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 1);
        assert_eq!(ids(&index.search("zeppelin").unwrap()), ["2026-12-10_093000"]);
        assert!(index.search("nothing").unwrap().is_empty());

        // Renamed: still found under its new title.
        f.store.rename("2026-12-10_093000", "Daily sync").unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 1);
        assert_eq!(ids(&index.search("daily").unwrap()), ["2026-12-10_093000"]);
        assert!(index.search("standup").unwrap().is_empty());

        // Deleted.
        fs::remove_dir_all(f.store.sessions.join("2026-12-10_093000")).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 1);
        assert!(index.search("zeppelin").unwrap().is_empty());
    }

    #[test]
    fn finds_meetings_by_who_was_invited() {
        let f = fixture();
        meeting(&f.store, "2026-12-10_093000", Some("My own name"), "- budget talk", "[00:00:01] Me: hi");
        meeting(&f.store, "2026-12-11_100000", None, "", "[00:00:01] Me: hi");
        let mut index = Index::open(&f.db).unwrap();
        index.reconcile(&f.store).unwrap();
        assert!(index.search("raman").unwrap().is_empty());

        // The calendar lookup (or Sync) writes event.json: re-indexed.
        let doc = crate::event::tests::DOC.replace("Priya", "Zoë");
        fs::write(f.store.sessions.join("2026-12-10_093000").join("event.json"), &doc).unwrap();
        fs::write(f.store.sessions.join("2026-12-11_100000").join("event.json"), doc.replace("Jordan Lee", "Sam Ito")).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 2);

        let hits = index.search("zoe").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].field, Field::People);
        assert!(hits[0].snippet.as_deref().unwrap().contains("\u{2}Zoë\u{3}"));
        assert_eq!(ids(&index.search("jordan").unwrap()), ["2026-12-10_093000"]);
        assert_eq!(ids(&index.search("budget zoe").unwrap()), ["2026-12-10_093000"]);

        // Renamed: the event's title still finds it; without notes the event titles it.
        assert_eq!(ids(&index.search("weekly sync").unwrap()).len(), 2);
        assert_eq!(index.search("weekly").unwrap().iter().filter(|h| h.field == Field::Title).count(), 2);
    }

    #[test]
    fn a_rebuilt_index_gives_the_same_results() {
        let f = fixture();
        meeting(&f.store, "2026-12-10_093000", Some("Pricing"), "- price goes up", "[00:00:01] Me: pricing talk");
        meeting(&f.store, "2026-12-12_140000", Some("Pricing again"), "- pricing pricing", "[00:00:01] Me: more");
        let mut index = Index::open(&f.db).unwrap();
        index.reconcile(&f.store).unwrap();
        let before = index.search("pricing").unwrap();
        assert_eq!(before.len(), 2);
        drop(index);

        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{suffix}", f.db.display()));
        }
        let mut index = Index::open(&f.db).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 2);
        assert_eq!(index.search("pricing").unwrap(), before);
    }

    #[test]
    fn a_damaged_database_is_replaced() {
        let f = fixture();
        fs::write(&f.db, "not a database").unwrap();
        let mut index = Index::open(&f.db).unwrap();
        assert_eq!(index.reconcile(&f.store).unwrap(), 0);
    }

    #[test]
    fn awkward_queries_never_fail() {
        let f = fixture();
        meeting(&f.store, "2026-12-10_093000", Some("C++ and AND"), "- it's \"quoted\" - NEAR(x)", "[00:00:01] Me: hi");
        let mut index = Index::open(&f.db).unwrap();
        index.reconcile(&f.store).unwrap();
        for q in ["", "   ", "\"", "-", "c++", "AND", "OR NOT", "NEAR(x", "it's", "\"quoted", "*", "a:b", "ü", "^x", "(", "{title}:x"] {
            assert!(index.search(q).is_ok(), "query {q:?}");
            assert!(index.search_any(q).is_ok(), "query {q:?}");
        }
        assert_eq!(ids(&index.search("c++").unwrap()), ["2026-12-10_093000"]);
        assert_eq!(ids(&index.search("AND").unwrap()), ["2026-12-10_093000"]);
    }

    #[test]
    fn queries_are_quoted_words() {
        assert_eq!(fts_query("  "), None);
        assert_eq!(fts_query("- !"), None);
        assert_eq!(fts_query("budget plan"), Some("\"budget\" \"plan\"*".into()));
        assert_eq!(fts_query("say \"hi"), Some("\"say\" \"\"\"hi\"*".into()));
        assert_eq!(fts_query_any("- !"), None);
        assert_eq!(fts_query_any("budget plan"), Some("\"budget\" OR \"plan\"".into()));
    }
}
