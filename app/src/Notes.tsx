import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask } from "@tauri-apps/plugin-dialog";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import Actions, { openCount, type MeetingActions } from "./Actions";
import { dateLine, dayLabel, longDayLabel } from "./dates";
import { showHotkey } from "./Settings";
import Waveform, { type WaveformData } from "./Waveform";
import WhosWho, { speakerClasses, type Picks, type Voices } from "./WhosWho";

/// One meeting in the list (meetings.rs).
type Status = "recording" | "queued" | "transcribing" | "telling-voices" | "writing" | "ready" | "no-notes" | "empty" | "no-transcript";
type Meeting = {
  id: string;
  startedAt: string;
  stoppedAt: string | null;
  /** The notes' title, else the calendar event's. */
  title: string | null;
  status: Status;
  /** From the calendar event: the organizer, then the others invited. */
  people: string[];
};
/// The calendar event a meeting was recorded during (crates/store/src/event.rs). Names only.
type CalendarEvent = {
  title: string;
  start: string;
  end: string;
  organizer: string | null;
  invited: string[];
  unnamed: number;
  teams: boolean;
  byYou: boolean;
};
/// One event Sync with calendar offers (sync.rs).
type SyncChoice = {
  title: string;
  start: string;
  end: string;
  teams: boolean;
  organizer: string | null;
  people: number;
  current: boolean;
};
type Synced = {
  retitled: string | null;
  keptRename: boolean;
  problem: string | null;
  canRegenerate: boolean;
};
type Problem = { title: string; message: string; copyForClaude: boolean };
type Detail = Meeting & {
  notes: string | null;
  fileName: string | null;
  template: string | null;
  model: string | null;
  transcript: string | null;
  bullets: string | null;
  problem: Problem | null;
  /** The audio is still there, so a missing transcript can be made again. */
  hasAudio: boolean;
  event: CalendarEvent | null;
  /** Who talked when, once it's been worked out. */
  waveform: WaveformData | null;
};
type Tab = "notes" | "transcript" | "voices" | "bullets";
/// What to show, from a notification or the menu (meetings.rs): a meeting, or My actions.
type Request = { id: string | null; tab: Tab | null };
/// A search result (crates/store). The snippet marks matches with \u0002 … \u0003.
type Hit = {
  id: string;
  field: "title" | "people" | "notes" | "bullets" | "transcript";
  snippet: string | null;
};

const STATUS: Record<Status, string> = {
  recording: "Recording…",
  queued: "Waiting to be transcribed…",
  transcribing: "Transcribing…",
  "telling-voices": "Telling voices apart…",
  writing: "Writing notes…",
  ready: "",
  "no-notes": "No notes",
  empty: "Nothing heard",
  "no-transcript": "No transcript",
};
const BUSY: Status[] = ["recording", "queued", "transcribing", "telling-voices", "writing"];

/// The Who's who tab's name, with what it needs from you.
function whosWho(voices: Voices | null) {
  const left = [voices?.unnamed ? `${voices.unnamed} unnamed` : "", voices?.guessed ? `${voices.guessed} to check` : ""].filter(Boolean);
  return left.length ? `Who's who (${left.join(", ")})` : "Who's who";
}

function minutes(m: Meeting) {
  if (!m.stoppedAt) return null;
  const n = Math.round((new Date(m.stoppedAt).getTime() - new Date(m.startedAt).getTime()) / 60000);
  return `${n} min`;
}

function time(m: Meeting) {
  return new Date(m.startedAt).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

/// First names of the people invited, for the list: "Dana, Sam, Lee +2".
function firstNames(people: string[]) {
  const FEW = 3;
  const names = people.slice(0, FEW).map((p) => p.split(/\s+/)[0]);
  return people.length > FEW ? `${names.join(", ")} +${people.length - FEW}` : names.join(", ");
}

function groupByDay(meetings: Meeting[]) {
  const groups: { label: string; meetings: Meeting[] }[] = [];
  for (const m of meetings) {
    const label = longDayLabel(new Date(m.startedAt));
    if (groups[groups.length - 1]?.label !== label) groups.push({ label, meetings: [] });
    groups[groups.length - 1].meetings.push(m);
  }
  return groups;
}

/// A snippet with its matches marked.
function Snippet({ text, label }: { text: string; label?: string }) {
  return (
    <span className="snippet">
      {label}
      {text.split("\u0002").map((part, i) => {
        if (i === 0) return part;
        const [match, rest] = part.split("\u0003");
        return (
          <span key={i}>
            <mark>{match}</mark>
            {rest}
          </span>
        );
      })}
    </span>
  );
}

/// The words searched for, for highlighting: lower case, roughly stemmed as the
/// index does ("decided" also highlights "decide"), matched at the start of a word.
function searchTerms(query: string) {
  return query
    .toLowerCase()
    .split(/\s+/)
    .map((w) => w.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, ""))
    .filter((w) => w)
    .map((w) => {
      const root = w.replace(/(ing|ed|es|s)$/, "");
      return root.length >= 3 ? root : w;
    });
}

/// Highlights the terms in an element with the CSS Custom Highlight API, which
/// doesn't change the page. Returns the first match.
function highlight(root: HTMLElement | null, terms: string[]): Range | null {
  const registry = (CSS as unknown as { highlights?: Map<string, unknown> }).highlights;
  if (!registry) return null;
  registry.delete("search");
  if (!root || !terms.length) return null;
  const ranges: Range[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = (node.textContent ?? "").toLowerCase();
    for (const term of terms) {
      for (let at = text.indexOf(term); at >= 0; at = text.indexOf(term, at + term.length)) {
        if (at > 0 && /[\p{L}\p{N}]/u.test(text[at - 1])) continue;
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + term.length);
        ranges.push(range);
      }
    }
  }
  if (!ranges.length) return null;
  const Highlight = (window as unknown as { Highlight: new (...r: Range[]) => unknown }).Highlight;
  registry.set("search", new Highlight(...ranges));
  ranges.sort((a, b) => a.compareBoundaryPoints(Range.START_TO_START, b));
  return ranges[0];
}

const TAB_OF: Record<Hit["field"], Tab> = {
  title: "notes",
  people: "notes",
  notes: "notes",
  bullets: "bullets",
  transcript: "transcript",
};

function titleOf(m: Meeting) {
  return m.title ?? (m.status === "ready" ? "Meeting" : STATUS[m.status]);
}

function hm(iso: string) {
  return new Date(iso).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

/// Who was invited, under the title: "With Dana Reyes, Sam Whitfield and Lee Park",
/// the organizer first, the first few, and the rest on a click.
function People({ event }: { event: CalendarEvent }) {
  const [all, setAll] = useState(false);
  const FEW = 8;
  const everyone = [...(event.organizer ? [event.organizer] : []), ...event.invited];
  if (!everyone.length) return null;
  const shown = all ? everyone : everyone.slice(0, FEW);
  const more = everyone.length - shown.length;
  const list =
    more > 0 || shown.length < 2 ? shown.join(", ") : `${shown.slice(0, -1).join(", ")} and ${shown[shown.length - 1]}`;
  return (
    <p className="people" title={event.organizer ? `Organized by ${event.organizer}` : undefined}>
      With {list}
      {more > 0 && (
        <button className="link" onClick={() => setAll(true)}>
          and {more} more
        </button>
      )}
    </p>
  );
}

/// The Record button at the foot of the meeting list: does what the hotkey does.
type Phase = "idle" | "starting" | "recording" | "stopping";
function RecordButton() {
  const [phase, setPhase] = useState<Phase>("idle");
  const [hotkey, setHotkey] = useState<string | null>(null);
  useEffect(() => {
    invoke<Phase>("recording_phase").then(setPhase, () => {});
    invoke<{ settings: { hotkey: string } }>("get_settings").then((v) => setHotkey(v.settings.hotkey), () => {});
    const unlisten = listen<Phase>("recording-phase", (e) => setPhase(e.payload));
    return () => {
      unlisten.then((f) => f());
    };
  }, []);
  const label = {
    idle: "Start recording",
    starting: "Starting…",
    recording: "Stop recording",
    stopping: "Stopping…",
  }[phase];
  return (
    <button
      className={`record ${phase}`}
      disabled={phase === "stopping"}
      onClick={() => invoke("toggle_recording")}
    >
      <span className="dot" />
      {label}
      {hotkey && (phase === "idle" || phase === "recording") && <span className="key">{showHotkey(hotkey)}</span>}
    </button>
  );
}

/// Sync with calendar: where its lookup is, per meeting.
type SyncState = { id: string; looking: true } | { id: string; choices: SyncChoice[] } | { id: string; error: string };

/// The events during the recording to pick from, likeliest first.
function SyncPicker({
  state,
  pick,
  cancel,
}: {
  state: SyncState;
  pick: (choice: number | null) => void;
  cancel: () => void;
}) {
  return (
    <div className="sync">
      {"looking" in state && <p className="muted">Looking at your calendar… This takes about 20 seconds.</p>}
      {"error" in state && (
        <>
          <p className="error">{state.error}</p>
          <div className="row">
            <button onClick={cancel}>Close</button>
          </div>
        </>
      )}
      {"choices" in state && (
        <>
          <p className="muted">
            {state.choices.length
              ? "Which calendar meeting was this?"
              : "Nothing on your calendar during this recording."}
          </p>
          <ul className="choices">
            {state.choices.map((c, i) => (
              <li key={i}>
                <button className={c.current ? "chosen" : ""} onClick={() => pick(i)}>
                  <span className="when">
                    {hm(c.start)}–{hm(c.end)}
                  </span>{" "}
                  {c.title}
                  <span className="muted">
                    {c.teams && " · Teams"}
                    {c.people > 0 && ` · ${c.people} ${c.people === 1 ? "other" : "others"}`}
                    {c.current && " · now"}
                  </span>
                </button>
              </li>
            ))}
            <li>
              <button onClick={() => pick(null)}>Not a calendar meeting</button>
            </li>
          </ul>
          <div className="row">
            <button onClick={cancel}>Cancel</button>
          </div>
        </>
      )}
    </div>
  );
}

/// `[00:01:02] Speaker: text` lines; anything else is shown as it is.
function Transcript({ text }: { text: string }) {
  const lines = text.split("\n").filter((l) => l.trim());
  if (!lines.length) return <p className="muted">The transcript is empty: nothing was heard.</p>;
  const classes = speakerClasses(text);
  return (
    <div className="transcript">
      {lines.map((line, i) => {
        const m = line.match(/^\[(\d\d:\d\d:\d\d)\]\s*([^:]+):\s?(.*)$/);
        if (!m) return <p key={i}>{line}</p>;
        return (
          <p key={i}>
            <span className="at">{m[1]}</span>
            <span className={classes[m[2]] ?? "speaker"}>{m[2]}</span>
            {m[3]}
          </p>
        );
      })}
    </div>
  );
}

/// `- [00:01:02] text` lines from the scratchpad.
function Bullets({ text }: { text: string }) {
  return (
    <ul className="bullets">
      {text
        .split("\n")
        .filter((l) => l.trim())
        .map((line, i) => {
          const m = line.match(/^-\s*\[(\d\d:\d\d:\d\d)\]\s?(.*)$/);
          return m ? (
            <li key={i}>
              <span className="at">{m[1]}</span>
              {m[2]}
            </li>
          ) : (
            <li key={i}>{line.replace(/^-\s*/, "")}</li>
          );
        })}
    </ul>
  );
}

/// No notes: the transcript is there, so Claude on claude.ai can write them, and they can be pasted back.
function Fallback({ detail, onSaved, flash }: { detail: Detail; onSaved: () => void; flash: (s: string) => void }) {
  const [text, setText] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setText(""), [detail.id]);

  async function copy() {
    try {
      await invoke("copy_prompt", { id: detail.id });
      flash("Prompt copied. Paste it into claude.ai.");
    } catch (e) {
      setError(String(e));
    }
  }
  async function save() {
    setSaving(true);
    setError(null);
    try {
      await invoke("save_pasted_notes", { id: detail.id, text });
      flash("Notes saved.");
      onSaved();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="fallback">
      {detail.problem && (
        <div className="problem">
          <strong>{detail.problem.title}</strong>
          <p>{detail.problem.message}</p>
        </div>
      )}
      <p>
        This meeting has no notes yet. <strong>Copy for Claude</strong> copies the whole prompt with the transcript;
        paste it into claude.ai, then paste the notes it writes below.
      </p>
      <div className="row">
        <button onClick={copy}>Copy for Claude</button>
      </div>
      <textarea
        placeholder="Paste the notes here (Markdown, starting with a # title)"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="row">
        <button className="primary" disabled={!text.trim() || saving} onClick={save}>
          {saving ? "Saving…" : "Save notes"}
        </button>
        {error && <span className="error">{error}</span>}
      </div>
    </div>
  );
}

export default function Notes() {
  const [meetings, setMeetings] = useState<Meeting[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  /// Meetings picked with ⌘-click or ⇧-click. More than one shows the selection instead of a meeting.
  const [marked, setMarked] = useState<string[]>([]);
  /// My actions, and whether they're shown instead of the selected meeting.
  const [actions, setActions] = useState<MeetingActions[]>([]);
  const [showActions, setShowActions] = useState(false);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [tab, setTab] = useState<Tab>("notes");
  const [templates, setTemplates] = useState<string[]>([]);
  const [showTemplates, setShowTemplates] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [message, setMessage] = useState<{ text: string; error?: boolean } | null>(null);
  /// What's typed in the search box, and its results (null when there's no search).
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<Hit[] | null>(null);
  const [sync, setSync] = useState<SyncState | null>(null);
  /// Who's who: the selected meeting's voices (null when they weren't told apart),
  /// and each meeting's picks not saved yet.
  const [voices, setVoices] = useState<Voices | null>(null);
  const [picks, setPicks] = useState<Record<string, Picks>>({});
  const notesRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const selectedRef = useRef<string | null>(null);
  selectedRef.current = selected;
  const queryRef = useRef(query);
  queryRef.current = query;
  /// The tab a picked search result opens on.
  const openOn = useRef<Tab | null>(null);
  /// The meeting, tab and search last scrolled to, so a reload doesn't scroll again.
  const scrolledTo = useRef("");

  const flash = useCallback((text: string, error = false) => {
    setMessage({ text, error });
    if (!error) setTimeout(() => setMessage((m) => (m?.text === text ? null : m)), 3000);
  }, []);

  const loadList = useCallback(async () => {
    const list = await invoke<Meeting[]>("list_meetings");
    setMeetings(list);
    setMarked((ids) => ids.filter((id) => list.some((m) => m.id === id)));
    // Keep the selection if it's still there; otherwise the newest meeting.
    if (!selectedRef.current || !list.some((m) => m.id === selectedRef.current)) {
      setSelected(list[0]?.id ?? null);
    }
  }, []);

  const loadActions = useCallback(() => invoke<MeetingActions[]>("my_actions").then(setActions, () => {}), []);

  const loadDetail = useCallback(async (id: string | null) => {
    if (!id) return setDetail(null);
    const voices = invoke<Voices | null>("meeting_voices", { id }).catch(() => null);
    try {
      const d = await invoke<Detail>("get_meeting", { id });
      if (selectedRef.current === id) setDetail(d);
      // A meeting from before waveforms: make one while its audio is there. The window
      // reloads when it's ready (once a launch, so a failure isn't tried again).
      if (!d.waveform && d.hasAudio && d.transcript !== null) invoke("make_waveform", { id }).catch(() => {});
    } catch (e) {
      if (selectedRef.current === id) setDetail(null);
    }
    const v = await voices;
    if (selectedRef.current === id) setVoices(v);
  }, []);

  const runSearch = useCallback(async (q: string) => {
    if (!q.trim()) return setHits(null);
    try {
      const found = await invoke<Hit[]>("search_meetings", { query: q });
      if (queryRef.current === q) setHits(found);
    } catch (e) {
      if (queryRef.current === q) setHits([]);
    }
  }, []);

  const reload = useCallback(() => {
    loadList();
    loadActions();
    loadDetail(selectedRef.current);
    runSearch(queryRef.current);
  }, [loadList, loadActions, loadDetail, runSearch]);

  // Search as you type, once typing pauses.
  useEffect(() => {
    if (!query.trim()) return setHits(null);
    const timer = setTimeout(() => runSearch(query), 120);
    return () => clearTimeout(timer);
  }, [query, runSearch]);

  // First load, a meeting asked for by a notification, and reloads on changes and focus.
  useEffect(() => {
    const show = ({ id, tab }: Request) => {
      setShowActions(id === null);
      if (id === null) return;
      if (id !== selectedRef.current) {
        openOn.current = tab;
        setSelected(id);
      } else if (tab) setTab(tab);
    };
    invoke<Request | null>("requested_meeting").then((request) => {
      if (request) show(request);
      loadList();
    });
    loadActions();
    invoke<string[]>("list_templates").then(setTemplates, () => {});
    const unlisten = [
      listen<Request>("select-meeting", (e) => {
        invoke("requested_meeting"); // already handled here
        show(e.payload);
        setMarked([]);
        loadList();
      }),
      listen("meetings-changed", reload),
      getCurrentWindow().onFocusChanged(({ payload: focused }) => focused && reload()),
    ];
    return () => unlisten.forEach((u) => u.then((f) => f()));
  }, [loadList, loadActions, reload]);

  // A newly selected meeting opens on its notes (or what to do without them),
  // or a search result on the tab where it matched.
  useEffect(() => {
    setRenaming(null);
    setShowTemplates(false);
    setTab(openOn.current ?? "notes");
    openOn.current = null;
    setDetail(null);
    setVoices(null);
    loadDetail(selected);
  }, [selected, loadDetail]);

  async function act(command: string, args: Record<string, unknown>, done?: string) {
    try {
      await invoke(command, args);
      if (done) flash(done);
      reload();
      return true;
    } catch (e) {
      flash(String(e), true);
      return false;
    }
  }

  async function copyMarkdown() {
    if (!detail?.notes || !notesRef.current) return;
    // HTML for Teams and Outlook, which don't format pasted Markdown; Markdown for everything else.
    const html = `<meta charset="utf-8">${notesRef.current.innerHTML}`;
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          "text/html": new Blob([html], { type: "text/html" }),
          "text/plain": new Blob([detail.notes], { type: "text/plain" }),
        }),
      ]);
      flash("Notes copied.");
    } catch (e) {
      flash(`Couldn't copy: ${e}`, true);
    }
  }

  async function regenerate(template: string) {
    setShowTemplates(false);
    if (!detail) return;
    const sure =
      !detail.notes ||
      (await ask(
        `The notes are written again from the transcript with the "${template}" template. This replaces the current notes, including any edits you made to them.`,
        { title: "Write the notes again?", kind: "warning", okLabel: "Write again", cancelLabel: "Cancel" },
      ));
    if (sure) act("regenerate_meeting", { id: detail.id, template }, "Writing the notes again…");
  }

  /// Sync with calendar: look up the events during the recording.
  async function startSync() {
    if (!detail) return;
    const id = detail.id;
    setSync({ id, looking: true });
    try {
      const choices = await invoke<SyncChoice[]>("calendar_events", { id });
      setSync((s) => (s?.id === id ? { id, choices } : s));
    } catch (e) {
      setSync((s) => (s?.id === id ? { id, error: String(e) } : s));
    }
  }

  /// One was picked: write it, then offer to write the notes again with the names.
  async function finishSync(choice: number | null) {
    if (!detail || !sync) return;
    const { id, notes } = detail;
    setSync(null);
    let synced: Synced;
    try {
      synced = await invoke<Synced>("sync_meeting", { id, choice });
    } catch (e) {
      flash(String(e), true);
      return;
    }
    reload();
    if (synced.problem) flash(`Synced, but the title couldn't change: ${synced.problem}`, true);
    else if (synced.retitled) flash(`Synced. Now called "${synced.retitled}".`);
    else if (synced.keptRename) flash("Synced. It keeps the name you gave it.");
    else flash(choice === null ? "Synced: not a calendar meeting." : "Synced.");
    if (!synced.canRegenerate) return;
    offerToWrite(
      detail,
      choice === null
        ? `The notes are written again from the transcript without the calendar meeting. This replaces the current notes, including any edits you made to them.`
        : notes
          ? `The notes are written again from the transcript, so they use the names of the people invited. This replaces the current notes, including any edits you made to them.`
          : `The notes are written from the transcript, using the names of the people invited.`,
    );
  }

  /// The names changed: asks before writing the notes with them, and does it.
  async function offerToWrite({ id, notes, template }: Detail, why: string) {
    const again = await ask(why, {
      title: notes ? "Write the notes again?" : "Write the notes now?",
      kind: notes ? "warning" : "info",
      okLabel: notes ? "Write again" : "Write notes",
      cancelLabel: "Not now",
    });
    const use = template && templates.includes(template) ? template : "default";
    if (again) act("regenerate_meeting", { id, template: use }, notes ? "Writing the notes again…" : "Writing the notes…");
  }

  /// Click selects one meeting; ⌘-click adds or removes one; ⇧-click selects a range, as in Finder.
  function pick(id: string, e: React.MouseEvent) {
    if (!meetings) return;
    setShowActions(false);
    const hit = hits?.find((h) => h.id === id);
    if (e.metaKey) {
      const current = marked.length ? marked : selected && !showActions ? [selected] : [];
      const next = current.includes(id) ? current.filter((m) => m !== id) : [...current, id];
      setMarked(next);
      if (next.length === 1) setSelected(next[0]);
      else if (!next.includes(selected ?? "")) setSelected(next[next.length - 1] ?? null);
      return;
    }
    if (e.shiftKey && selected && shown.some((m) => m.id === selected)) {
      const a = shown.findIndex((m) => m.id === selected);
      const b = shown.findIndex((m) => m.id === id);
      setMarked(shown.slice(Math.min(a, b), Math.max(a, b) + 1).map((m) => m.id));
      return;
    }
    setMarked([]);
    if (id === selected) {
      if (hit) setTab(TAB_OF[hit.field]);
    } else {
      openOn.current = hit ? TAB_OF[hit.field] : null;
      setSelected(id);
    }
  }

  /// The list as shown: every meeting, or the search results, most relevant first.
  const byId = new Map((meetings ?? []).map((m) => [m.id, m]));
  const shown: Meeting[] = hits ? hits.map((h) => byId.get(h.id)).filter((m): m is Meeting => !!m) : (meetings ?? []);

  const many = marked.length > 1;
  const chosen = many ? marked : selected && !showActions ? [selected] : [];

  async function remove() {
    if (!meetings || !chosen.length) return;
    const one = chosen.length === 1 ? meetings.find((m) => m.id === chosen[0]) : null;
    if (one && BUSY.includes(one.status)) return;
    const sure = await ask(
      one
        ? `"${titleOf(one)}" moves to the Trash: its recording, transcript, bullets and notes. Put Back in the Trash restores it.`
        : `${chosen.length} meetings move to the Trash: their recordings, transcripts, bullets and notes. Put Back in the Trash restores them.`,
      {
        title: one ? "Delete this meeting?" : `Delete ${chosen.length} meetings?`,
        kind: "warning",
        okLabel: "Move to Trash",
        cancelLabel: "Cancel",
      },
    );
    if (!sure) return;
    // Afterwards, select the meeting below the last one deleted (or above the first).
    const indexes = chosen
      .map((id) => shown.findIndex((m) => m.id === id))
      .filter((i) => i >= 0)
      .sort((a, b) => a - b);
    const next = indexes.length
      ? (shown.slice(indexes[indexes.length - 1] + 1).find((m) => !chosen.includes(m.id)) ??
        shown.slice(0, indexes[0]).reverse().find((m) => !chosen.includes(m.id)))
      : undefined;
    try {
      await invoke("delete_meetings", { ids: chosen });
      flash(one ? "Moved to the Trash." : `${chosen.length} meetings moved to the Trash.`);
    } catch (e) {
      flash(String(e), true);
    }
    setMarked([]);
    setSelected(next?.id ?? (hits ? null : (meetings.find((m) => !chosen.includes(m.id))?.id ?? null)));
    reload();
  }

  // ⌘⌫ deletes the selection, as in Finder.
  const removeRef = useRef(remove);
  removeRef.current = remove;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
      if (e.metaKey && e.key === "Backspace" && !typing) {
        e.preventDefault();
        removeRef.current();
      }
      if (e.metaKey && e.key === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  async function rename() {
    if (!detail || renaming === null) return;
    const title = renaming.trim();
    if (title && title !== detail.title && !(await act("rename_meeting", { id: detail.id, title }))) return;
    setRenaming(null);
  }

  const busy = detail ? BUSY.includes(detail.status) : false;
  // Click the title to rename: once there's a notes file, and not while it's being written.
  const canRename = !!detail?.fileName && !busy;
  const startRename = () => setRenaming(detail?.title ?? "");
  const hasTranscript = !!detail?.transcript?.trim();

  // Highlight what was searched for in the meeting shown, and scroll to it once.
  const terms = hits ? searchTerms(query).join(" ") : "";
  useEffect(() => {
    const first = highlight(contentRef.current, terms ? terms.split(" ") : []);
    const key = `${detail?.id}|${tab}|${terms}`;
    if (first && detail && scrolledTo.current !== key) {
      scrolledTo.current = key;
      first.startContainer.parentElement?.scrollIntoView({ block: "center" });
    }
  }, [detail, tab, terms]);

  function item(m: Meeting, hit?: Hit) {
    return (
      <button
        key={m.id}
        className={(many ? marked.includes(m.id) : m.id === selected && !showActions) ? "item selected" : "item"}
        onClick={(e) => pick(m.id, e)}
      >
        <span className={m.title ? "title" : "title untitled"}>{titleOf(m)}</span>
        <span className="sub">
          {hit && `${dayLabel(new Date(m.startedAt))} · `}
          {time(m)}
          {minutes(m) && ` · ${minutes(m)}`}
          {m.title && STATUS[m.status] ? ` · ${STATUS[m.status]}` : m.people.length > 0 && ` · ${firstNames(m.people)}`}
        </span>
        {hit?.snippet && <Snippet text={hit.snippet} label={hit.field === "people" ? "Invited: " : undefined} />}
      </button>
    );
  }

  return (
    <div className="notes-window">
      {/* The title bar is see-through: this strip under it moves the window. */}
      <div className="titlebar" data-tauri-drag-region />
      <nav className="list">
        <label className="search">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
            <circle cx="11" cy="11" r="7" />
            <path d="M20 20l-3.5-3.5" />
          </svg>
          <input
            ref={searchRef}
            type="search"
            placeholder="Search your notes"
            value={query}
            spellCheck={false}
            onChange={(e) => {
              setQuery(e.target.value);
              setMarked([]);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                setQuery("");
                e.currentTarget.blur();
              }
            }}
          />
        </label>
        <div className="scroll">
          {meetings === null ? null : hits ? (
            shown.length === 0 ? (
              <p className="muted empty">No meetings match.</p>
            ) : (
              <section>
                <h2>
                  {shown.length} {shown.length === 1 ? "meeting" : "meetings"}
                </h2>
                {hits.map((h) => byId.get(h.id) && item(byId.get(h.id)!, h))}
              </section>
            )
          ) : meetings.length === 0 ? (
            <p className="muted empty">No meetings yet. Start a recording from the menu bar.</p>
          ) : (
            <>
              <button
                className={showActions && !many ? "item my-actions selected" : "item my-actions"}
                onClick={() => {
                  setMarked([]);
                  setShowActions(true);
                }}
              >
                <span className="title">My actions</span>
                {openCount(actions) > 0 && <span className="count">{openCount(actions)}</span>}
              </button>
              {groupByDay(meetings).map((g) => (
                <section key={g.label}>
                  <h2>{g.label}</h2>
                  {g.meetings.map((m) => item(m))}
                </section>
              ))}
            </>
          )}
        </div>
        <RecordButton />
      </nav>

      <main className="viewer">
        {many && meetings ? (
          <div className="many">
            <h1>{marked.length} meetings selected</h1>
            <ul>
              {meetings
                .filter((m) => marked.includes(m.id))
                .map((m) => (
                  <li key={m.id}>
                    <span className={m.title ? "" : "muted"}>{titleOf(m)}</span>
                    <span className="muted">
                      {" "}
                      · {dayLabel(new Date(m.startedAt))} {time(m)}
                    </span>
                  </li>
                ))}
            </ul>
            <div className="row">
              <button className="danger-solid" onClick={remove}>
                Move {marked.length} to Trash
              </button>
              <button onClick={() => setMarked([])}>Cancel</button>
            </div>
            <p className="muted hint">⌘-click adds or removes a meeting, ⇧-click selects a range, ⌘⌫ deletes.</p>
            {message && <p className={message.error ? "message error" : "message"}>{message.text}</p>}
          </div>
        ) : showActions ? (
          <Actions
            meetings={actions}
            onTick={setActions}
            reload={loadActions}
            open={(id) => {
              setShowActions(false);
              if (id === selected) setTab("notes");
              else setSelected(id);
            }}
          />
        ) : !detail ? (
          message && <p className={message.error ? "message error pad" : "message pad"}>{message.text}</p>
        ) : (
          <>
            <header>
              <div className="heading">
              <div className="titles">
              <p className="date-line">{dateLine(new Date(detail.startedAt), detail.stoppedAt ? new Date(detail.stoppedAt) : null)}</p>
              {renaming !== null ? (
                <input
                  className="rename"
                  autoFocus
                  onFocus={(e) => e.target.select()}
                  value={renaming}
                  onChange={(e) => setRenaming(e.target.value)}
                  onBlur={rename}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing) rename();
                    if (e.key === "Escape") setRenaming(null);
                  }}
                />
              ) : (
                <h1
                  className={canRename ? "title editable" : "title"}
                  title={canRename ? "Click to rename" : undefined}
                  role={canRename ? "button" : undefined}
                  tabIndex={canRename ? 0 : undefined}
                  onClick={canRename ? startRename : undefined}
                  onKeyDown={(e) => {
                    if (canRename && e.key === "Enter") startRename();
                  }}
                >
                  {titleOf(detail)}
                </h1>
              )}
              {detail.event && <People key={detail.id} event={detail.event} />}
              </div>
              <div className="tabs">
                {(
                  [
                    ["notes", "Notes", true],
                    ["transcript", "Transcript", detail.transcript !== null],
                    ["voices", whosWho(voices), !!voices],
                    ["bullets", "My bullets", !!detail.bullets],
                  ] as const
                ).map(([key, label, enabled]) =>
                  enabled ? (
                    <button key={key} className={tab === key ? "tab active" : "tab"} onClick={() => setTab(key)}>
                      {label}
                    </button>
                  ) : null,
                )}
              </div>
              </div>
              {detail.waveform && detail.waveform.bars.length > 0 && (
                <Waveform key={detail.id} data={detail.waveform} classes={speakerClasses(detail.transcript ?? "")} />
              )}
              <div className="toolbar">
                <button disabled={!detail.notes || busy} onClick={copyMarkdown}>
                  Copy as Markdown
                </button>
                <button disabled={!detail.fileName || busy} onClick={() => act("open_in_editor", { id: detail.id })}>
                  Open in editor
                </button>
                <span className="menu-anchor">
                  <button disabled={!hasTranscript || busy} onClick={() => setShowTemplates((s) => !s)}>
                    {detail.notes ? "Regenerate ▾" : "Write notes ▾"}
                  </button>
                  {showTemplates && (
                    <div className="menu">
                      {templates.map((t) => (
                        <button key={t} onClick={() => regenerate(t)}>
                          {t}
                          {t === detail.template && " (current)"}
                        </button>
                      ))}
                    </div>
                  )}
                </span>
                <button
                  disabled={busy || sync?.id === detail.id}
                  title="Find this meeting on your calendar, for its title and who was invited"
                  onClick={startSync}
                >
                  Sync with calendar
                </button>
                <button className="danger" disabled={busy} onClick={remove}>
                  Delete
                </button>
              </div>
              {message && <p className={message.error ? "message error" : "message"}>{message.text}</p>}
              {sync?.id === detail.id && <SyncPicker state={sync} pick={finishSync} cancel={() => setSync(null)} />}
            </header>

            <div className="content" ref={contentRef}>
              {busy && <p className="muted">{STATUS[detail.status]}</p>}
              {tab === "notes" && detail.notes && (
                <>
                  <div className="markdown" ref={notesRef}>
                    <Markdown remarkPlugins={[remarkGfm]}>{detail.notes}</Markdown>
                  </div>
                  <p className="colophon">
                    {detail.model === "pasted"
                      ? "Pasted from Claude."
                      : `Written by ${detail.model ?? "Claude"}${detail.template ? ` with the ${detail.template} template` : ""}.`}
                  </p>
                </>
              )}
              {tab === "notes" && !detail.notes && detail.status === "no-notes" && (
                <Fallback detail={detail} onSaved={reload} flash={flash} />
              )}
              {tab === "notes" && !detail.notes && detail.status === "empty" && (
                <p className="muted">Nothing was heard in this recording, so there are no notes.</p>
              )}
              {tab === "notes" && !detail.notes && detail.status === "no-transcript" && (
                <>
                  {detail.problem && (
                    <div className="problem">
                      <strong>{detail.problem.title}</strong>
                      <p>{detail.problem.message}</p>
                    </div>
                  )}
                  {detail.hasAudio ? (
                    <>
                      <p className="muted">This recording has no transcript yet, so there are no notes.</p>
                      <button
                        className="primary"
                        disabled={busy}
                        onClick={() => act("transcribe_meeting", { id: detail.id }, "Transcribing…")}
                      >
                        Transcribe and write notes
                      </button>
                    </>
                  ) : (
                    <p className="muted">This recording has no transcript, and its audio has been deleted.</p>
                  )}
                </>
              )}
              {tab === "transcript" && detail.transcript !== null && <Transcript text={detail.transcript} />}
              {tab === "voices" && voices && (
                <WhosWho
                  key={detail.id}
                  id={detail.id}
                  data={voices}
                  classes={speakerClasses(detail.transcript ?? "")}
                  picks={picks[detail.id] ?? {}}
                  setPicks={(p) => setPicks((all) => ({ ...all, [detail.id]: p }))}
                  busy={busy}
                  flash={flash}
                  onSaved={(renamed) => {
                    flash(renamed ? "Saved. The transcript has the names." : "Names confirmed.");
                    reload();
                    if (!renamed) return; // the notes have them already
                    offerToWrite(
                      detail,
                      detail.notes
                        ? `The notes are written again from the transcript, so they use the names you picked. This replaces the current notes, including any edits you made to them.`
                        : `The notes are written from the transcript, using the names you picked.`,
                    );
                  }}
                />
              )}
              {tab === "bullets" && detail.bullets && <Bullets text={detail.bullets} />}
            </div>
          </>
        )}
      </main>
    </div>
  );
}
