//! My actions: the tasks the notes say are yours, from every meeting, and
//! ticking them off.
//!
//! There's no list of its own anywhere. An action is a line in a meeting file,
//! `- [ ] **Owner**: task (due) [00:12:40]`, and ticking it writes `[x]` there,
//! so the notes, an editor and this always agree.

use serde::Serialize;

use crate::{Store, TRANSCRIPT_MARK, body_of, event::fold};

/// One task in a meeting's notes.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    /// The whole line as the file has it: what `set_done` looks for.
    pub line: String,
    pub done: bool,
    pub owner: String,
    /// What to do, without the owner, due date and timestamp.
    pub task: String,
    /// As it was said ("Friday"), never worked out to a date.
    pub due: Option<String>,
    /// When it came up in the recording, hh:mm:ss.
    pub at: Option<String>,
}

/// One meeting's actions that are yours.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MeetingActions {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub actions: Vec<Action>,
}

impl Store {
    /// The actions owned by any of `names`, by meeting, newest first. Meetings
    /// without any are left out.
    pub fn my_actions(&self, names: &[String]) -> Vec<MeetingActions> {
        let names: Vec<String> = names.iter().map(|n| fold(n.trim())).filter(|n| !n.is_empty()).collect();
        let files = self.meeting_files();
        let mut found = Vec::new();
        for id in self.ids() {
            let Some(file) = files.get(&id) else { continue };
            let Ok(content) = std::fs::read_to_string(file) else { continue };
            let actions: Vec<Action> = notes_part(&content).1.lines().filter_map(parse).filter(|a| is_mine(&a.owner, &names)).collect();
            if !actions.is_empty() {
                let meeting = self.meeting(&id, Some(file));
                found.push(MeetingActions { id, title: meeting.title, started_at: meeting.started_at, actions });
            }
        }
        found
    }

    /// Ticks an action, or unticks it: `line` as [`Action::line`] gave it. The
    /// rest of the file stays as it is.
    pub fn set_done(&self, id: &str, line: &str, done: bool) -> Result<(), String> {
        self.session(id)?;
        let file = self.meeting_file(id).ok_or("This meeting has no notes file.")?;
        let content = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let updated = mark(&content, line, done).ok_or("These notes have changed since. Have another look at the list.")?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let tmp = file.with_file_name(format!(".{name}.tmp"));
        std::fs::write(&tmp, updated).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
    }
}

/// Where the notes start in a meeting file, and the notes: never the transcript.
fn notes_part(content: &str) -> (usize, &str) {
    let body = body_of(content);
    let notes = body.rfind(TRANSCRIPT_MARK).map_or(body, |cut| &body[..cut]);
    (content.len() - body.len(), notes)
}

/// The file with the first line that is exactly `line` ticked or unticked.
fn mark(content: &str, line: &str, done: bool) -> Option<String> {
    parse(line)?;
    let (mut at, notes) = notes_part(content);
    for l in notes.split_inclusive('\n') {
        if l.trim_end_matches(['\n', '\r']) == line {
            let tick = at + line.find('[')? + 1;
            return Some(format!("{}{}{}", &content[..tick], if done { "x" } else { " " }, &content[tick + 1..]));
        }
        at += l.len();
    }
    None
}

/// `- [ ] **Owner**: task (due) [00:12:40]`. The due date and the timestamp are
/// optional; a checkbox without an owner isn't an action.
fn parse(line: &str) -> Option<Action> {
    let text = line.trim();
    let rest = text.strip_prefix("- [").or_else(|| text.strip_prefix("* ["))?;
    let (done, rest) = match rest.strip_prefix("x]").or_else(|| rest.strip_prefix("X]")) {
        Some(rest) => (true, rest),
        None => (false, rest.strip_prefix(" ]")?),
    };
    let (owner, rest) = rest.trim_start().strip_prefix("**")?.split_once("**")?;
    let owner = owner.trim().trim_end_matches(':').trim();
    let mut task = rest.trim_start().trim_start_matches(':').trim();

    let mut at = None;
    while let Some((before, stamp)) = task.strip_suffix(']').and_then(|t| t.rsplit_once('[')) {
        if !is_time(stamp) {
            break;
        }
        at = Some(stamp.to_string());
        task = before.trim_end_matches([' ', ',']);
    }
    let mut due = None;
    if let Some((before, inside)) = task.strip_suffix(')').and_then(|t| t.rsplit_once('(')) {
        if !before.trim().is_empty() && !inside.trim().is_empty() && !inside.contains(')') {
            due = Some(inside.trim().to_string());
            task = before.trim_end();
        }
    }
    if owner.is_empty() || task.is_empty() {
        return None;
    }
    Some(Action { line: line.to_string(), done, owner: owner.to_string(), task: task.to_string(), due, at })
}

/// 00:12:40 or 12:40.
fn is_time(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether the owner is one of `names` (folded), alone or with others ("Sam and Priya").
fn is_mine(owner: &str, names: &[String]) -> bool {
    fold(owner)
        .replace(" and ", ",")
        .split([',', '&', '/', '+'])
        .any(|part| names.iter().any(|n| n == part.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "---\nsession: \"/x/ID\"\ntemplate: default\n---\n\n# Planning\n\n## Action items\n\n\
        - [ ] **Sam**: Send the plan (Friday) [00:12:40]\n\
        - [x] **Sam and Zoë**: Book a room [00:13:00]\n\
        - [ ] **Priya**: Check the budget [00:14:00]\n\
        - [ ] Not anyone's\n\n---\n\n## Transcript\n\n- [ ] **Sam**: Send the plan (Friday) [00:12:40]\n";

    fn store(meetings: &[(&str, &str)]) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { notes: dir.path().join("notes"), sessions: dir.path().join("sessions") };
        std::fs::create_dir_all(&store.notes).unwrap();
        for (id, text) in meetings {
            std::fs::create_dir_all(store.sessions.join(id)).unwrap();
            std::fs::write(store.notes.join(format!("{id}.md")), text.replace("ID", id)).unwrap();
        }
        (dir, store)
    }

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_an_action_line() {
        let a = parse("- [ ] **Sam**: Send the plan (v2) to Jo (by Friday) [00:12:40], [00:15:02]").unwrap();
        assert_eq!((a.done, a.owner.as_str(), a.task.as_str()), (false, "Sam", "Send the plan (v2) to Jo"));
        assert_eq!((a.due.as_deref(), a.at.as_deref()), (Some("by Friday"), Some("00:12:40")));

        let a = parse("  * [X] **Sam:** Ring them back").unwrap();
        assert_eq!((a.done, a.owner.as_str(), a.task.as_str(), a.due, a.at), (true, "Sam", "Ring them back", None, None));

        for not in ["- a point", "- [ ] no owner", "- [ ] **Sam**:", "**Sam**: x", "", "- [", "- [ ] **Sam"] {
            assert_eq!(parse(not), None, "{not}");
        }
    }

    #[test]
    fn mine_is_my_name_alone_or_shared() {
        let me = names(&["zoe", "zoe lim"]);
        for owner in ["Zoë", "ZOE LIM", "Sam and Zoë", "Sam, Zoë", "Zoë/Sam", "Sam & Zoe"] {
            assert!(is_mine(owner, &me), "{owner}");
        }
        for owner in ["Sam", "Zoë Park", "Zoey", "Others", ""] {
            assert!(!is_mine(owner, &me), "{owner}");
        }
    }

    #[test]
    fn my_actions_are_by_meeting_newest_first() {
        let other = "---\nsession: \"/x/ID\"\n---\n\n# Other\n\n- [ ] **Priya**: Nothing for Sam\n";
        let (_dir, store) = store(&[("2026-12-10_093000", NOTES), ("2026-12-11_093000", other), ("2026-12-12_093000", NOTES)]);
        let found = store.my_actions(&names(&["Sam", " "]));
        let ids: Vec<&str> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["2026-12-12_093000", "2026-12-10_093000"]);
        assert_eq!(found[0].title.as_deref(), Some("Planning"));
        // Not the line in the transcript.
        let tasks: Vec<(&str, bool)> = found[0].actions.iter().map(|a| (a.task.as_str(), a.done)).collect();
        assert_eq!(tasks, [("Send the plan", false), ("Book a room", true)]);
        assert!(store.my_actions(&[]).is_empty());
    }

    #[test]
    fn ticking_changes_one_character() {
        let id = "2026-12-10_093000";
        let (_dir, store) = store(&[(id, NOTES)]);
        let file = store.meeting_file(id).unwrap();
        let before = std::fs::read_to_string(&file).unwrap();
        let open = "- [ ] **Sam**: Send the plan (Friday) [00:12:40]";
        let ticked = open.replace("[ ]", "[x]");

        store.set_done(id, open, true).unwrap();
        let after = std::fs::read_to_string(&file).unwrap();
        assert_eq!(after, before.replacen(open, &ticked, 1));
        // The old line is gone from the notes; the transcript's copy doesn't count.
        assert!(store.set_done(id, open, true).is_err());

        store.set_done(id, &ticked, false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        assert_eq!(std::fs::read_dir(&store.notes).unwrap().count(), 1);
        assert!(store.set_done(id, "# Planning", true).is_err());
        assert!(store.set_done("../x", open, true).is_err());
    }
}
