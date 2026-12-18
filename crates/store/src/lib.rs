//! Past meetings, as the files on disk have them, their search index and
//! audio retention.
//! Shared by the app and `minutely-mcp`, so both see the same meetings.
//!
//! A meeting is a session folder. Its notes are the meeting file in the notes
//! folder, found through the session's `meeting-file.txt` or the `session:` line
//! in a file's header, so a file renamed in Finder is still found. The files are
//! the source of truth; the index (see [`index`]) is only for search and can be
//! rebuilt from them at any time.
//!
//! Callers know a meeting by its session folder's name (its id), never a path.

pub mod actions;
pub mod event;
pub mod index;
pub mod retention;
pub mod settings;
pub mod waveform;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

pub use actions::{Action, MeetingActions};
pub use event::Event;
pub use index::{Field, Hit, Index};
pub use settings::Settings;
pub use waveform::Waveform;

/// Where the meetings are.
#[derive(Clone, Debug)]
pub struct Store {
    /// The meeting files (`~/Documents/Meeting Notes`).
    pub notes: PathBuf,
    /// The session folders (`~/Library/Application Support/Minutely/sessions`).
    pub sessions: PathBuf,
}

impl Store {
    /// The folders the CLI uses too: the notes folder from MINUTELY_NOTES_DIR,
    /// else `settings.json`, else ~/Documents/Meeting Notes; the sessions in
    /// Application Support.
    pub fn locate() -> Store {
        Store { notes: Settings::load().notes_folder_in_use(), sessions: data_dir().join("sessions") }
    }

    /// The session folder for an id, if it is one.
    pub fn session(&self, id: &str) -> Result<PathBuf, String> {
        let valid = !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\']);
        let path = self.sessions.join(id);
        if valid && path.is_dir() { Ok(path) } else { Err(format!("no meeting {id}")) }
    }

    /// Every session id, newest first.
    pub fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(&self.sessions)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|id| !id.starts_with('.'))
            .collect();
        ids.sort();
        ids.reverse();
        ids
    }

    /// Session id → meeting file. The session's `meeting-file.txt` wins; otherwise
    /// the notes folder's headers say which session each file belongs to.
    pub fn meeting_files(&self) -> HashMap<String, PathBuf> {
        let mut files = HashMap::new();
        for path in std::fs::read_dir(&self.notes).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())) {
            if path.extension().is_none_or(|e| e != "md") {
                continue;
            }
            if let Some(session) = read_header(&path).and_then(|h| h.session) {
                if let Some(id) = Path::new(&session).file_name() {
                    files.insert(id.to_string_lossy().into_owned(), path);
                }
            }
        }
        for entry in std::fs::read_dir(&self.sessions).into_iter().flatten().filter_map(|e| e.ok()) {
            let pointer = entry.path().join("meeting-file.txt");
            if let Ok(file) = std::fs::read_to_string(&pointer) {
                let file = PathBuf::from(file.trim());
                if file.is_file() {
                    files.insert(entry.file_name().to_string_lossy().into_owned(), file);
                }
            }
        }
        files
    }

    /// The meeting file of one session.
    pub fn meeting_file(&self, id: &str) -> Option<PathBuf> {
        self.meeting_files().remove(id)
    }

    /// One meeting, with the status its files show.
    pub fn meeting(&self, id: &str, file: Option<&Path>) -> Meeting {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Meta {
            started_at: Option<String>,
            stopped_at: Option<String>,
        }
        let session = self.sessions.join(id);
        let meta: Option<Meta> = read(&session.join("meta.json")).and_then(|s| serde_json::from_str(&s).ok());
        let status = if file.is_some() {
            Status::Ready
        } else {
            match read(&session.join("transcript.txt")) {
                Some(t) if t.trim().is_empty() => Status::Empty,
                Some(_) => Status::NoNotes,
                None => Status::NoTranscript,
            }
        };
        let (started_at, stopped_at) = match meta {
            Some(m) => (m.started_at.unwrap_or_else(|| folder_time(id)), m.stopped_at),
            None => (folder_time(id), None),
        };
        let event = event::read(&session);
        let title = file.map(file_title).or_else(|| event.as_ref().map(|e| e.title.clone()));
        let people = event.map(|e| e.people()).unwrap_or_default();
        Meeting { id: id.to_string(), started_at, stopped_at, title, status, people }
    }

    /// Every meeting, newest first.
    pub fn list(&self) -> Vec<Meeting> {
        let files = self.meeting_files();
        self.ids().iter().map(|id| self.meeting(id, files.get(id).map(PathBuf::as_path))).collect()
    }

    /// Everything there is to show for one meeting.
    pub fn contents(&self, id: &str) -> Result<Contents, String> {
        let session = self.session(id)?;
        let file = self.meeting_file(id);
        let header = file.as_deref().and_then(read_header).unwrap_or_default();
        let content = file.as_deref().and_then(read);
        Ok(Contents {
            meeting: self.meeting(id, file.as_deref()),
            notes: content.as_deref().map(notes_of),
            file_name: file.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()),
            template: header.template,
            model: header.model,
            transcript: transcript(&session, content.as_deref()),
            bullets: bullets(&session),
            event: event::read(&session),
            waveform: waveform::read(&session),
        })
    }

    /// Renamed in the app: sets the title as [`Store::set_title`] does, and
    /// keeps it in the session's `title.txt`, so writing the notes again or
    /// syncing with the calendar keeps it rather than the event's title.
    pub fn rename(&self, id: &str, title: &str) -> Result<PathBuf, String> {
        let file = self.set_title(id, title)?;
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        std::fs::write(self.sessions.join(id).join(TITLE_FILE), format!("{title}\n")).map_err(|e| e.to_string())?;
        Ok(file)
    }

    /// The title the user gave the meeting in the app, if they renamed it.
    pub fn renamed(&self, id: &str) -> Option<String> {
        read(&self.sessions.join(id).join(TITLE_FILE)).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }

    /// Sets the notes' `# ` title and renames the meeting file to match,
    /// refusing a name that's taken. Returns the new file.
    pub fn set_title(&self, id: &str, title: &str) -> Result<PathBuf, String> {
        let session = self.session(id)?;
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let safe = safe_file_name(&title);
        if safe.is_empty() {
            return Err("The title needs some letters or numbers.".into());
        }
        let file = self.meeting_file(id).ok_or_else(|| "This meeting has no notes file.".to_string())?;
        let content = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let updated = retitle(&content, &title);

        // "2026-12-14 1656 Old title.md" keeps its date and time.
        let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let parts: Vec<&str> = stem.splitn(3, ' ').collect();
        let stamp = match parts[..] {
            [date, time, ..] if date.len() == 10 && time.len() == 4 && time.bytes().all(|b| b.is_ascii_digit()) => {
                format!("{date} {time}")
            }
            _ => {
                let t = folder_time(id).replace('T', " ").replace(':', "");
                t.get(..15).unwrap_or(&t).to_string()
            }
        };
        let target = file.with_file_name(format!("{stamp} {safe}.md"));
        let same_file = target.to_string_lossy().to_lowercase() == file.to_string_lossy().to_lowercase();
        if target.exists() && !same_file {
            return Err(format!("There's already a meeting file called {}.", target.file_name().unwrap().to_string_lossy()));
        }
        let tmp = file.with_file_name(format!(".{stamp} {safe}.md.tmp"));
        std::fs::write(&tmp, updated).map_err(|e| e.to_string())?;
        if !same_file {
            std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        } else {
            // Only the case changed (or nothing): replace in place.
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
        }
        std::fs::write(session.join("meeting-file.txt"), target.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        Ok(target)
    }
}

/// A session's title as renamed in the app. The CLI's `titled` reads it too.
pub const TITLE_FILE: &str = "title.txt";

/// `~/Library/Application Support/Minutely`.
pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join("Library")
        .join("Application Support")
        .join("Minutely")
}

/// The search index's database: `~/Library/Application Support/Minutely/index.sqlite`.
pub fn index_path() -> PathBuf {
    data_dir().join("index.sqlite")
}

/// One row of the list.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    /// The session folder's name, e.g. 2026-12-14_173105.
    pub id: String,
    /// ISO 8601: from meta.json when there is one, else the folder name (local time).
    pub started_at: String,
    pub stopped_at: Option<String>,
    /// The notes' `# ` heading, else the meeting file's name, else the
    /// calendar event's title (while the notes are still being written, or
    /// when there are none).
    pub title: Option<String>,
    pub status: Status,
    /// From the calendar event: the organizer, then the others invited, by name.
    pub people: Vec<String>,
}

/// What a meeting has. The store only knows what the files show (`Ready` and
/// below); the app knows the rest.
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Recording,
    Queued,
    Transcribing,
    /// Telling the voices on the other side apart, after the words.
    TellingVoices,
    Writing,
    Ready,
    /// A transcript but no notes (they failed, or were never written).
    NoNotes,
    /// The transcript is empty: nothing was heard.
    Empty,
    /// No transcript: transcription failed, or never ran.
    NoTranscript,
}

/// Everything there is to show for one meeting.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Contents {
    #[serde(flatten)]
    pub meeting: Meeting,
    /// The meeting file's notes, without its header and the transcript appended to it.
    pub notes: Option<String>,
    pub file_name: Option<String>,
    pub template: Option<String>,
    pub model: Option<String>,
    pub transcript: Option<String>,
    pub bullets: Option<String>,
    /// The calendar event it was recorded during, if there is one.
    pub event: Option<Event>,
    /// Who talked when, and how loud, if it's been worked out.
    pub waveform: Option<Waveform>,
}

#[derive(Default, Debug)]
pub struct Header {
    pub session: Option<String>,
    pub template: Option<String>,
    pub model: Option<String>,
}

/// The YAML header of a meeting file. Only the first few lines are read.
pub fn read_header(file: &Path) -> Option<Header> {
    use std::io::{BufRead, BufReader};
    let reader = BufReader::new(std::fs::File::open(file).ok()?);
    let mut lines = reader.lines().map_while(Result::ok);
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut header = Header::default();
    for line in lines.take(20) {
        if line.trim() == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches('"').to_string();
        match key.trim() {
            "session" => header.session = Some(value),
            "template" => header.template = Some(value),
            "model" => header.model = Some(value),
            _ => {}
        }
    }
    Some(header)
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// "2026-12-14_163855" → "2026-12-14T16:38:55", which the page reads as local time.
pub fn folder_time(id: &str) -> String {
    let b = id.as_bytes();
    if b.len() == 17 && b[10] == b'_' {
        format!("{}T{}:{}:{}", &id[..10], &id[11..13], &id[13..15], &id[15..17])
    } else {
        id.to_string()
    }
}

const TRANSCRIPT_MARK: &str = "\n---\n\n## Transcript\n";

/// After the header, if there is one.
fn body_of(content: &str) -> &str {
    if let Some(rest) = content.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n") {
            return &rest[end + 5..];
        }
    }
    content
}

/// The notes part of a meeting file: after the header, before the appended transcript.
pub fn notes_of(content: &str) -> String {
    let mut body = body_of(content);
    if let Some(cut) = body.rfind(TRANSCRIPT_MARK) {
        body = &body[..cut];
    }
    body.trim().to_string()
}

/// The transcript appended to a meeting file, if there is one.
fn transcript_of(content: &str) -> Option<String> {
    let body = body_of(content);
    body.rfind(TRANSCRIPT_MARK).map(|at| body[at + TRANSCRIPT_MARK.len()..].trim().to_string())
}

/// The session's transcript, else the one in its meeting file (the session's
/// may be gone while the file still has it).
pub fn transcript(session: &Path, meeting_file: Option<&str>) -> Option<String> {
    read(&session.join("transcript.txt")).or_else(|| meeting_file.and_then(transcript_of))
}

/// The user's own bullets, if they wrote any.
/// Whether a session still has audio to transcribe: a WAV with more than its header.
pub fn has_audio(session: &Path) -> bool {
    retention::AUDIO_FILES
        .iter()
        .any(|f| std::fs::metadata(session.join(f)).is_ok_and(|m| m.len() > 8192))
}

pub fn bullets(session: &Path) -> Option<String> {
    read(&session.join("bullets.md")).filter(|b| !b.trim().is_empty())
}

pub fn title_of(notes: &str) -> Option<String> {
    notes.lines().find_map(|l| l.strip_prefix("# ")).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// The notes' `# ` title, else the file name without its date and time.
fn file_title(file: &Path) -> String {
    read(file).as_deref().map(notes_of).as_deref().and_then(title_of).unwrap_or_else(|| {
        // "2026-12-14 1656 Standup" → "Standup"
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        stem.splitn(3, ' ').nth(2).unwrap_or(&stem).to_string()
    })
}

/// Same rules as the CLI's `safeFileName`.
pub fn safe_file_name(title: &str) -> String {
    let cleaned: String =
        title.chars().map(|c| if "/\\:*?\"<>|#`".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(80).collect::<String>().trim().to_string()
}

/// The meeting file with its first `# ` line after the header set to the title,
/// or one added if there's none.
pub fn retitle(content: &str, title: &str) -> String {
    let body_start = content
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n").map(|end| 4 + end + 5))
        .unwrap_or(0);
    let (head, body) = content.split_at(body_start);
    let mut done = false;
    let mut lines: Vec<String> = body
        .split('\n')
        .map(|line| {
            if !done && line.starts_with("# ") {
                done = true;
                format!("# {title}")
            } else {
                line.to_string()
            }
        })
        .collect();
    if !done {
        let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
        lines.splice(first..first, [format!("# {title}"), String::new()]);
    }
    format!("{head}{}", lines.join("\n"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const FILE: &str = "---\ndate: 2026-12-10T09:30:00+11:00\nsession: \"/x/2026-12-10_093000\"\ntemplate: default\nmodel: m\n---\n\n# Old title\n\n## Topic\n\n- a point\n\n---\n\n## Transcript\n\n[00:00:01] Me: hello  \n";

    #[test]
    fn notes_drop_header_and_transcript() {
        assert_eq!(notes_of(FILE), "# Old title\n\n## Topic\n\n- a point");
        assert_eq!(notes_of("# Just notes\n\n- x\n"), "# Just notes\n\n- x");
        assert_eq!(title_of(&notes_of(FILE)).as_deref(), Some("Old title"));
        assert_eq!(transcript_of(FILE).as_deref(), Some("[00:00:01] Me: hello"));
        assert_eq!(transcript_of("# Just notes\n"), None);
    }

    #[test]
    fn retitle_keeps_everything_else() {
        let out = retitle(FILE, "New: title");
        assert_eq!(out, FILE.replace("# Old title", "# New: title"));
        let none = "---\na: b\n---\n\n## Topic\n";
        assert_eq!(retitle(none, "T"), "---\na: b\n---\n\n# T\n\n## Topic\n");
    }

    #[test]
    fn the_event_titles_a_meeting_without_notes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { notes: dir.path().join("notes"), sessions: dir.path().join("sessions") };
        std::fs::create_dir_all(&store.notes).unwrap();
        let session = store.sessions.join("2026-12-10_093000");
        std::fs::create_dir_all(&session).unwrap();

        // From before milestone 5: no event.json.
        let m = store.meeting("2026-12-10_093000", None);
        assert_eq!((m.title, m.people.len()), (None, 0));
        assert!(store.contents("2026-12-10_093000").unwrap().event.is_none());

        std::fs::write(session.join("event.json"), event::tests::DOC).unwrap();
        let m = store.meeting("2026-12-10_093000", None);
        assert_eq!(m.title.as_deref(), Some("Weekly sync"));
        assert_eq!(m.people, ["Priya Raman", "Jordan Lee"]);
        assert_eq!(store.contents("2026-12-10_093000").unwrap().event.unwrap().invited, ["Jordan Lee"]);

        // The notes' title wins once there are notes.
        let file = store.notes.join("2026-12-10 0930 Weekly sync.md");
        std::fs::write(&file, FILE.replace("/x/2026-12-10_093000", &session.to_string_lossy())).unwrap();
        assert_eq!(store.meeting("2026-12-10_093000", Some(&file)).title.as_deref(), Some("Old title"));
    }

    #[test]
    fn a_rename_is_kept_and_set_title_isnt() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { notes: dir.path().join("notes"), sessions: dir.path().join("sessions") };
        std::fs::create_dir_all(&store.notes).unwrap();
        let session = store.sessions.join("2026-12-10_093000");
        std::fs::create_dir_all(&session).unwrap();
        let file = store.notes.join("2026-12-10 0930 Old title.md");
        std::fs::write(&file, FILE.replace("/x/2026-12-10_093000", &session.to_string_lossy())).unwrap();

        let file = store.set_title("2026-12-10_093000", "Weekly sync").unwrap();
        assert!(file.ends_with("2026-12-10 0930 Weekly sync.md"));
        assert_eq!(store.renamed("2026-12-10_093000"), None);

        store.rename("2026-12-10_093000", "  My   name ").unwrap();
        assert_eq!(store.renamed("2026-12-10_093000").as_deref(), Some("My name"));
        assert_eq!(store.list()[0].title.as_deref(), Some("My name"));
    }

    #[test]
    fn file_names_match_the_cli() {
        assert_eq!(safe_file_name("  Q3: plan / review #2 "), "Q3 plan review 2");
        assert_eq!(safe_file_name("::"), "");
        assert_eq!(folder_time("2026-12-14_163855"), "2026-12-14T16:38:55");
    }
}
