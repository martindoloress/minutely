import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import { dayLabel } from "./dates";

/** One of the last 20 dictations, newest first (`history.rs`). */
type Entry = { text: string; at: number };

function words(text: string) {
  return text.split(/\s+/).filter(Boolean).length;
}

function time(at: number) {
  return new Date(at * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

/** The entries in runs of the same day, keeping their order. */
function byDay(entries: Entry[]) {
  const days: { label: string; entries: Entry[] }[] = [];
  for (const e of entries) {
    const label = dayLabel(new Date(e.at * 1000));
    const last = days[days.length - 1];
    if (last?.label === label) last.entries.push(e);
    else days.push({ label, entries: [e] });
  }
  return days;
}

export default function Dictations() {
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState<Entry | null>(null);
  const copiedTimer = useRef<number | undefined>(undefined);

  useEffect(() => {
    const load = () => invoke<Entry[]>("list_dictations").then(setEntries);
    load();
    const unlisten = listen("dictations-changed", load);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (entries ?? []).filter((e) => !q || e.text.toLowerCase().includes(q));
  }, [entries, query]);

  async function copy(e: Entry) {
    await invoke("copy_dictation", { text: e.text });
    setCopied(e);
    window.clearTimeout(copiedTimer.current);
    copiedTimer.current = window.setTimeout(() => setCopied(null), 1500);
  }

  async function clearAll() {
    const yes = await ask("This deletes all your dictations from Minutely. It can't be undone.", {
      title: "Clear all dictations?",
      kind: "warning",
      okLabel: "Clear all",
      cancelLabel: "Cancel",
    });
    if (yes) await invoke("clear_dictations");
  }

  const newest = entries?.[0];

  return (
    <main className="dictations">
      <header className="head">
        <div className="title" data-tauri-drag-region>
          Dictations
        </div>
      </header>
      <div className="page">
        <div className="top">
          <div>
            <h1>Dictations</h1>
            <p className="lead">Your last 20, text only. The audio is never kept.</p>
          </div>
          <div className="tools">
            <label className="search">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
                <circle cx="11" cy="11" r="7" />
                <path d="M20 20l-3.5-3.5" />
              </svg>
              <input
                type="search"
                placeholder="Search dictations"
                aria-label="Search dictations"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </label>
            <button className="quiet" onClick={clearAll} disabled={!entries?.length}>
              Clear all
            </button>
          </div>
        </div>

        {entries && entries.length === 0 && (
          <p className="empty">Nothing yet. Hold the dictation hotkey, speak and let go: what you say is pasted at the cursor and kept here too.</p>
        )}
        {entries && entries.length > 0 && shown.length === 0 && <p className="empty">No dictation has “{query.trim()}” in it.</p>}

        {byDay(shown).map((day) => (
          <section key={day.label}>
            <h2>{day.label}</h2>
            <ul>
              {day.entries.map((e, i) => (
                <li key={`${e.at}-${i}`} className={e === newest ? "newest" : undefined}>
                  <span className="at">{time(e.at)}</span>
                  <div className="body">
                    <p>{e.text}</p>
                    <span className="count">{words(e.text) === 1 ? "1 word" : `${words(e.text)} words`}</span>
                  </div>
                  <button className={e === newest ? "primary" : undefined} onClick={() => copy(e)}>
                    {copied === e ? "Copied" : "Copy"}
                  </button>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </main>
  );
}
