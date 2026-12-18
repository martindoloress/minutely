import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";

type Status = "idle" | "listening" | "transcribing" | "pasted" | "copied" | "error";

/** What `dictation.rs` sends: the status, the mic level (0–1), and an error's message. */
type Update = { status: Status; level: number; message?: string };

const BARS = 9;
/** Middle bars move most, like a voice. */
const SHAPE = [0.35, 0.55, 0.75, 0.9, 1, 0.9, 0.75, 0.55, 0.35];

/** A pen, for Writing…, and a tick, for Pasted (as in the mockup). */
const Pen = () => (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
    <path d="M4 20l4-1 11-11-3-3L5 16z" />
    <path d="M14 6l3 3" />
  </svg>
);
const Tick = () => (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" aria-hidden="true">
    <path d="M5 12l5 5 9-10" />
  </svg>
);

/**
 * The dictation pill, on paper: Listening (an oxblood dot and bars, with what
 * whisper has heard so far on a card above), Writing… while it transcribes or
 * polishes, then Pasted, Copied or the error for a moment before it hides.
 */
export default function Pill() {
  const [status, setStatus] = useState<Status>("listening");
  const [message, setMessage] = useState("");
  const [caption, setCaption] = useState("");
  const [levels, setLevels] = useState<number[]>(() => Array(BARS).fill(0));
  const smoothed = useRef(0);

  useEffect(() => {
    document.documentElement.classList.add("pill-window");
    const stop = listen<Update>("dictation", ({ payload }) => {
      // Idle hides the window; keep what it showed, so it doesn't change as it goes.
      if (payload.status === "idle") return;
      setStatus(payload.status);
      setMessage(payload.message ?? "");
      if (payload.status !== "listening") return;
      // Rise fast, fall slowly, so the bars don't flicker.
      const s = smoothed.current;
      smoothed.current = payload.level > s ? payload.level : s * 0.7 + payload.level * 0.3;
      const level = smoothed.current;
      setLevels(SHAPE.map((k, i) => Math.max(0.1, level * k * (0.85 + 0.3 * Math.abs(Math.sin(Date.now() / 120 + i))))));
    });
    const stopCaption = listen<string>("dictation-caption", ({ payload }) => setCaption(payload));
    return () => {
      stop.then((f) => f());
      stopCaption.then((f) => f());
    };
  }, []);

  // The caption is for while you speak and while it's written; once it's done
  // it goes, and an error's message takes its place.
  const card = status === "error" ? message : status === "listening" || status === "transcribing" ? caption : "";

  return (
    <div className="pill-stack">
      {card && (
        <div className={status === "error" ? "pill-caption error" : "pill-caption"}>
          <p>{card}</p>
        </div>
      )}
      <div className={`pill ${status}`} role="status" aria-live="polite">
        {status === "listening" && (
          <>
            <span className="pill-dot" />
            <div className="pill-bars" aria-label="Listening">
              {levels.map((l, i) => (
                <span key={i} style={{ transform: `scaleY(${l})` }} />
              ))}
            </div>
          </>
        )}
        {status === "transcribing" && (
          <>
            <Pen />
            Writing…
          </>
        )}
        {status === "pasted" && (
          <>
            <Tick />
            Pasted
          </>
        )}
        {status === "copied" && (
          <>
            Copied <kbd>⌘V</kbd>
          </>
        )}
        {status === "error" && "Couldn't dictate"}
      </div>
    </div>
  );
}
