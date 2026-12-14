import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/// What the app says about the recording (scratchpad.rs).
type Session = { id: string; elapsedMs: number };

/// One bullet: seconds since the recording started, and what was typed.
type Bullet = { at: number; text: string };

/// [hh:mm:ss], the same as the transcript, so Claude can match the two up.
function stamp(seconds: number) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(seconds / 3600))}:${pad(Math.floor(seconds / 60) % 60)}:${pad(seconds % 60)}`;
}

/// The bullets.md text: every bullet, and what's being typed so nothing is lost.
function markdown(bullets: Bullet[], draft: Bullet | null) {
  return [...bullets, ...(draft ? [draft] : [])]
    .filter((b) => b.text.trim())
    .map((b) => `- [${stamp(b.at)}] ${b.text.trim()}\n`)
    .join("");
}

export default function Scratchpad() {
  const [session, setSession] = useState<{ id: string; startedAt: number } | null>(null);
  const [bullets, setBullets] = useState<Bullet[]>([]);
  const [draft, setDraft] = useState<Bullet | null>(null);
  const [now, setNow] = useState(Date.now());
  const [error, setError] = useState<string | null>(null);
  // Only write once something was typed, so an empty page never replaces a file.
  const dirty = useRef(false);
  /// The session the page shows, to tell a new recording from the same one announced again.
  const current = useRef<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLOListElement>(null);

  const seconds = session ? Math.max(0, Math.floor((now - session.startedAt) / 1000)) : 0;

  // A new recording (or none) starts a fresh page.
  useEffect(() => {
    const begin = (s: Session | null) => {
      input.current?.focus();
      if ((s?.id ?? null) === current.current) return;
      current.current = s?.id ?? null;
      dirty.current = false;
      setBullets([]);
      setDraft(null);
      setError(null);
      setSession(s ? { id: s.id, startedAt: Date.now() - s.elapsedMs } : null);
    };
    invoke<Session | null>("scratchpad_session").then(begin);
    const unlisten = listen<Session | null>("scratchpad-session", (e) => begin(e.payload));
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);

  // Save on every change: the file is small, and a crash then loses nothing.
  useEffect(() => {
    if (!session || !dirty.current) return;
    invoke("save_bullets", { id: session.id, text: markdown(bullets, draft) }).then(
      () => setError(null),
      (e) => setError(String(e)),
    );
  }, [session, bullets, draft]);

  const typeDraft = (text: string) => {
    dirty.current = true;
    // The time is when you started typing: closest to what was being said.
    setDraft(text ? { at: draft?.at ?? seconds, text } : null);
  };

  const addDraft = () => {
    if (!draft?.text.trim()) return;
    setBullets((b) => [...b, { ...draft, text: draft.text.trim() }]);
    setDraft(null);
    requestAnimationFrame(() => list.current?.lastElementChild?.scrollIntoView());
  };

  const edit = (i: number, text: string) => {
    dirty.current = true;
    setBullets((b) => b.map((x, j) => (j === i ? { ...x, text } : x)));
  };

  // A bullet emptied out goes away when you leave it.
  const tidy = () => setBullets((b) => b.filter((x) => x.text.trim()));

  if (!session) {
    return (
      <main className="scratchpad">
        <p className="muted">Not recording. Open the scratchpad from the menu while recording.</p>
      </main>
    );
  }

  return (
    <main className="scratchpad">
      <header>
        <span className="rec" aria-hidden /> Recording <span className="clock">{stamp(seconds)}</span>
      </header>
      <ol ref={list}>
        {bullets.map((b, i) => (
          <li key={i}>
            <span className="at">{stamp(b.at)}</span>
            <input
              value={b.text}
              onChange={(e) => edit(i, e.target.value)}
              onBlur={tidy}
              onKeyDown={(e) => e.key === "Enter" && input.current?.focus()}
              aria-label={`Note at ${stamp(b.at)}`}
            />
          </li>
        ))}
      </ol>
      <input
        ref={input}
        className="draft"
        autoFocus
        placeholder={bullets.length ? "Another note, then Enter" : "Type what matters, then Enter"}
        value={draft?.text ?? ""}
        onChange={(e) => typeDraft(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && !e.nativeEvent.isComposing && addDraft()}
      />
      {error ? <p className="error">Not saved: {error}</p> : <p className="muted hint">Saved as you type. Claude expands these from the transcript.</p>}
    </main>
  );
}
