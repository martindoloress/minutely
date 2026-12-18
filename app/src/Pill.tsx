import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";

/** What `dictation.rs` sends: the status and the mic level, 0–1. */
type Update = { status: "idle" | "listening" | "transcribing"; level: number };

const BARS = 7;
/** Middle bars move most, like a voice. */
const SHAPE = [0.45, 0.7, 0.9, 1, 0.9, 0.7, 0.45];

/**
 * The dictation pill: a waveform while listening, dots while transcribing, and
 * above it what whisper has heard so far (its last two lines), kept while it
 * transcribes so you can see what's about to be pasted.
 */
export default function Pill() {
  const [status, setStatus] = useState<Update["status"]>("listening");
  const [caption, setCaption] = useState("");
  const [levels, setLevels] = useState<number[]>(() => Array(BARS).fill(0));
  const smoothed = useRef(0);

  useEffect(() => {
    document.documentElement.classList.add("pill-window");
    const stop = listen<Update>("dictation", ({ payload }) => {
      setStatus(payload.status);
      if (payload.status !== "listening") return;
      // Rise fast, fall slowly, so the bars don't flicker.
      const s = smoothed.current;
      smoothed.current = payload.level > s ? payload.level : s * 0.7 + payload.level * 0.3;
      const level = smoothed.current;
      setLevels(SHAPE.map((k, i) => Math.max(0.12, level * k * (0.85 + 0.3 * Math.abs(Math.sin(Date.now() / 120 + i))))));
    });
    const stopCaption = listen<string>("dictation-caption", ({ payload }) => setCaption(payload));
    return () => {
      stop.then((f) => f());
      stopCaption.then((f) => f());
    };
  }, []);

  return (
    <div className="pill-stack">
      {caption && (
        <div className="pill-caption">
          <p>{caption}</p>
        </div>
      )}
      <div className="pill" aria-live="polite">
        {status === "transcribing" ? (
          <div className="pill-dots" aria-label="Transcribing">
            <span />
            <span />
            <span />
          </div>
        ) : (
          <div className="pill-bars" aria-label="Listening">
            {levels.map((l, i) => (
              <span key={i} style={{ transform: `scaleY(${l})` }} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
