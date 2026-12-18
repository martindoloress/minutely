import { useEffect, useRef, useState } from "react";

/// Who talked when, and how loud (crates/store/src/waveform.rs).
export type WaveformData = {
  seconds: number;
  bars: { level: number; speaker: string | null }[];
};

/// How far apart the bars are drawn, and how tall the strip is.
const PITCH = 6;
const HEIGHT = 20;
/// How many people the key names before "+N more".
const NAMED = 3;

/// The colour for a speaker: Me in oxblood, a voice the transcript names in its
/// Who's who colour, and anyone else (Others, or a voice the transcript calls
/// Others) in a quiet grey. `classes` is speakerClasses() of the transcript.
function colourOf(speaker: string, classes: Record<string, string>): string {
  if (speaker === "Me") return "var(--oxblood)";
  const voice = classes[speaker]?.match(/voice-(\d)/);
  return voice ? `var(--voice-${voice[1]})` : "var(--others)";
}

/// What the key calls a speaker: a voice the transcript doesn't name is Others there.
function nameOf(speaker: string, classes: Record<string, string>): string {
  return speaker === "Me" || classes[speaker]?.includes("voice-") ? speaker : "Others";
}

/// The bars squeezed into `columns`: each column's speaker is whoever has most of
/// its bars, and its level their average there, so loud and quiet stretches differ.
function columnsOf(data: WaveformData, columns: number) {
  const out: { level: number; speaker: string | null; at: number }[] = [];
  const n = data.bars.length;
  for (let c = 0; c < columns; c++) {
    const from = Math.floor((c * n) / columns);
    const to = Math.max(from + 1, Math.floor(((c + 1) * n) / columns));
    const count = new Map<string, number>();
    const total = new Map<string, number>();
    for (const bar of data.bars.slice(from, to)) {
      if (!bar.speaker) continue;
      count.set(bar.speaker, (count.get(bar.speaker) ?? 0) + 1);
      total.set(bar.speaker, (total.get(bar.speaker) ?? 0) + bar.level);
    }
    let speaker: string | null = null;
    for (const [s, k] of count) if (speaker === null || k > count.get(speaker)!) speaker = s;
    out.push({ speaker, level: speaker ? total.get(speaker)! / count.get(speaker)! : 0, at: (from / n) * data.seconds });
  }
  return out;
}

function clock(seconds: number) {
  const s = Math.round(seconds);
  const mm = String(Math.floor(s / 60) % 60).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${mm}:${ss}` : `${Math.floor(s / 60)}:${ss}`;
}

/// The meeting's waveform, under its title, with a key: Me, then the voices in the
/// transcript's order, so each has the colour it has in the transcript and Who's who.
export default function Waveform({ data, classes }: { data: WaveformData; classes: Record<string, string> }) {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [everyone, setEveryone] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => setWidth(Math.floor(entry.contentRect.width)));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const columns = Math.max(0, Math.min(data.bars.length, Math.floor(width / PITCH)));
  const cols = columnsOf(data, columns);

  // The key: Me, then whoever talked most, and how many more.
  const talk = new Map<string, number>();
  for (const b of data.bars) if (b.speaker) talk.set(nameOf(b.speaker, classes), (talk.get(nameOf(b.speaker, classes)) ?? 0) + 1);
  const byTalk = [...talk.keys()].filter((s) => s !== "Me").sort((a, b) => talk.get(b)! - talk.get(a)!);
  const shown = everyone ? byTalk : byTalk.slice(0, NAMED);
  const named = [...(talk.has("Me") ? ["Me"] : []), ...shown];
  const more = byTalk.length - NAMED;

  return (
    <div className="waveform" ref={ref}>
      <svg
        width={columns * PITCH}
        height={HEIGHT}
        role="img"
        aria-label={`Who spoke when, over ${clock(data.seconds)}`}
        strokeWidth={2}
        strokeLinecap="round"
      >
        {cols.map((col, i) => {
          // Nobody talking is a short stub, so the line carries on through a pause.
          const half = col.speaker ? 1 + col.level * 8 : 0.5;
          const x = i * PITCH + 3;
          return (
            <g key={i}>
              <title>{`${col.speaker ? nameOf(col.speaker, classes) : "Nobody"} · ${clock(col.at)}`}</title>
              {/* A wider see-through strip, so the hover finds the bar. */}
              <rect x={i * PITCH} y={0} width={PITCH} height={HEIGHT} fill="transparent" />
              <line
                x1={x}
                x2={x}
                y1={HEIGHT / 2 - half}
                y2={HEIGHT / 2 + half}
                stroke={col.speaker ? colourOf(col.speaker, classes) : "var(--rule)"}
              />
            </g>
          );
        })}
      </svg>
      {named.length > 0 && (
        <div className={everyone ? "key everyone" : "key"}>
          {named.map((s) => (
            <span key={s}>
              <span className="dot" style={{ background: s === "Others" ? "var(--others)" : colourOf(s, classes) }} />
              {s}
            </span>
          ))}
          {more > 0 && (
            <button className="link" onClick={() => setEveryone((e) => !e)}>
              {everyone ? "Fewer" : `+${more} more`}
            </button>
          )}
          <span className="length">{clock(data.seconds)}</span>
        </div>
      )}
    </div>
  );
}
