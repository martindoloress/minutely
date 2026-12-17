import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Markdown from "react-markdown";
import { dayLabel } from "./dates";

/// A task in a meeting's notes that's yours (crates/store/src/actions.rs).
type Action = {
  /** Its whole line in the meeting file: how it's found again to tick it. */
  line: string;
  done: boolean;
  owner: string;
  task: string;
  /** As it was said: "Friday". */
  due: string | null;
  at: string | null;
};
export type MeetingActions = { id: string; title: string | null; startedAt: string; actions: Action[] };

export function openCount(meetings: MeetingActions[]) {
  return meetings.reduce((n, m) => n + m.actions.filter((a) => !a.done).length, 0);
}

/// The same for an action whether it's ticked or not.
function keyOf(id: string, a: Action) {
  return `${id} ${a.line.replace(/\[[xX]\]/, "[ ]")}`;
}

/// My actions: what the notes say you took on, by meeting. The ticks are in the
/// meeting files themselves.
export default function Actions({
  meetings,
  open,
  onTick,
  reload,
}: {
  meetings: MeetingActions[];
  open: (id: string) => void;
  /** Shows these instead, until they're loaded again. */
  onTick: (meetings: MeetingActions[]) => void;
  reload: () => void;
}) {
  const [showDone, setShowDone] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const left = openCount(meetings);
  const done = meetings.reduce((n, m) => n + m.actions.length, 0) - left;
  const groups = meetings
    .map((m) => ({ ...m, actions: m.actions.filter((a) => showDone || !a.done) }))
    .filter((m) => m.actions.length);

  /// The list and the count change on the click; the file is written after.
  async function tick(id: string, a: Action) {
    const ticked = { ...a, done: !a.done, line: a.line.replace(/\[[ xX]\]/, a.done ? "[ ]" : "[x]") };
    setError(null);
    onTick(meetings.map((m) => (m.id === id ? { ...m, actions: m.actions.map((b) => (b === a ? ticked : b)) } : m)));
    try {
      await invoke("set_action_done", { id, line: a.line, done: ticked.done });
    } catch (e) {
      setError(String(e));
    }
    reload();
  }

  return (
    <>
      <header className="actions-header">
        <h1>My actions</h1>
        <p className="muted meta">
          {left === 0 ? "Nothing left to do" : `${left} to do`}
          {done > 0 && (
            <button className="link" onClick={() => setShowDone((s) => !s)}>
              {showDone ? "Hide done" : `Show done (${done})`}
            </button>
          )}
        </p>
        {error && <p className="message error">{error}</p>}
      </header>
      <div className="content actions">
        {meetings.length === 0 && (
          <p className="muted">
            Tasks you took on in a meeting show up here: the ones under your name in the notes' action items. Your name
            in the notes is set in Settings.
          </p>
        )}
        {groups.map((m) => (
          <section key={m.id}>
            <h2>
              <button title="Open this meeting's notes" onClick={() => open(m.id)}>
                {m.title ?? "Meeting"}
              </button>
              <span className="muted"> · {dayLabel(new Date(m.startedAt))}</span>
            </h2>
            <ul>
              {m.actions.map((a) => (
                <li key={keyOf(m.id, a)} className={a.done ? "done" : ""}>
                  <label>
                    <input type="checkbox" checked={a.done} onChange={() => tick(m.id, a)} />
                    <span>
                      <Markdown components={{ p: ({ children }) => <>{children}</> }}>{a.task}</Markdown>
                      {a.due && <span className="due">{a.due}</span>}
                      {/ and |[,&/+]/.test(a.owner) && <span className="muted"> · {a.owner}</span>}
                    </span>
                  </label>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </>
  );
}
