import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";

/// One voice on the other side of the call (WhosWho.swift).
export type Voice = {
  id: number;
  name?: string;
  source?: "you" | "teams" | "clues" | "guess";
  /** Why it's probably them, when the name is a guess. */
  reason?: string;
  /** You said it's the same person as this voice. */
  sameAs?: number;
  /** What the transcript calls it. */
  label: string;
  seconds: number;
  lines: { time: string; text: string }[];
  /** Where it talks on its own in the audio, while that's kept. */
  clip?: { start: number; end: number };
};
export type Voices = {
  voices: Voice[];
  /** Invited, or seen in Teams. */
  people: string[];
  /** Voices worth asking about. */
  unnamed: number;
  /** Names that are guesses, to confirm or change. */
  guessed: number;
};

/// What you've picked for a voice: a name, another voice, or (neither) not known.
type Pick = { name?: string; sameAs?: number };
/// The picks not saved yet, by voice.
export type Picks = Record<number, Pick>;

const SOURCE = { you: "named by you", teams: "from Teams", clues: "from what was said", guess: "a guess" };

/// A colour for each speaker in the transcript, in order of first appearance. Others
/// keeps its usual colour, unless it's the few lines left over from named voices.
export function speakerClasses(transcript: string): Record<string, string> {
  const labels = new Set<string>();
  for (const line of transcript.split("\n")) {
    const m = line.match(/^\[\d\d:\d\d:\d\d\]\s*([^:]+):/);
    if (m && m[1] !== "Me" && m[1] !== "Others") labels.add(m[1]);
  }
  const classes: Record<string, string> = { Me: "speaker me", Others: labels.size ? "speaker leftover" : "speaker" };
  [...labels].forEach((label, i) => (classes[label] = `speaker voice-${i % 7}`));
  return classes;
}

function talked(seconds: number) {
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
  return `${Math.round(seconds / 60)} min`;
}

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/// Plays one clip at a time, and only when asked.
function usePlayer(id: string, onError: (e: string) => void) {
  const [playing, setPlaying] = useState<number | null>(null);
  const context = useRef<AudioContext | null>(null);
  const source = useRef<AudioBufferSourceNode | null>(null);
  /// Which click is the latest, so a slow clip doesn't start after another, or after Stop.
  const turn = useRef(0);

  function stop() {
    turn.current++;
    if (source.current) source.current.onended = null;
    source.current?.stop();
    source.current = null;
    setPlaying(null);
  }
  async function play(voice: Voice) {
    stop();
    if (!voice.clip) return;
    const mine = turn.current;
    setPlaying(voice.id);
    try {
      // Made in the click, which is what lets it make a sound.
      const audio = (context.current ??= new AudioContext());
      audio.resume();
      const wav = await invoke<ArrayBuffer>("voice_clip", { id, ...voice.clip });
      const buffer = await audio.decodeAudioData(wav);
      if (turn.current !== mine) return;
      const node = audio.createBufferSource();
      node.buffer = buffer;
      node.connect(audio.destination);
      node.onended = stop;
      node.start();
      source.current = node;
    } catch (e) {
      if (turn.current !== mine) return;
      setPlaying(null);
      onError(String(e));
    }
  }
  useEffect(
    () => () => {
      turn.current++;
      source.current?.stop();
      context.current?.close();
    },
    [],
  );
  return { playing, play, stop };
}

export default function WhosWho({
  id,
  data,
  classes,
  picks,
  setPicks,
  busy,
  onSaved,
  flash,
}: {
  id: string;
  data: Voices;
  classes: Record<string, string>;
  picks: Picks;
  setPicks: (picks: Picks) => void;
  busy: boolean;
  /** `renamed`: a name changed, rather than guesses only being confirmed. */
  onSaved: (renamed: boolean) => void;
  flash: (text: string, error?: boolean) => void;
}) {
  const { voices, people } = data;
  const { playing, play, stop } = usePlayer(id, (e) => flash(e, true));
  /// The voice whose name is being typed.
  const [typing, setTyping] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);

  /// How a voice is now, with what's been picked.
  const now = (v: Voice): Pick => picks[v.id] ?? { name: v.name, sameAs: v.sameAs };
  const byId = new Map(voices.map((v) => [v.id, v]));
  const changed = voices.filter((v) => picks[v.id]);
  /// Guesses left as they are: saving confirms them.
  const guesses = voices.filter((v) => v.source === "guess" && !picks[v.id]);

  /// The voice that stands for this one's person.
  function person(v: Voice): Voice {
    let p = v;
    for (let i = 0; i < voices.length; i++) {
      const next = byId.get(now(p).sameAs ?? -1);
      if (!next) break;
      p = next;
    }
    return p;
  }
  const nameOf = (v: Voice) => now(person(v)).name?.trim() || `Speaker ${person(v).id}`;

  /// A reason is written before the names are known: puts them in.
  const named = (reason: string) =>
    reason.replace(/Speaker (\d+)/g, (label, n) => {
      const v = byId.get(Number(n));
      return v ? nameOf(v) : label;
    });

  function set(v: Voice, pick: Pick) {
    const next = { ...picks, [v.id]: pick };
    const asItWas = pick.name === v.name && pick.sameAs === v.sameAs && (pick.name || pick.sameAs || v.source === "you");
    if (asItWas) delete next[v.id];
    setPicks(next);
  }

  function choose(v: Voice, value: string) {
    const [kind, rest] = [value.slice(0, 2), value.slice(2)];
    setTyping(kind === "t:" ? v.id : null);
    if (kind === "n:") set(v, { name: rest });
    else if (kind === "s:") set(v, { sameAs: Number(rest) });
    else if (kind === "?:") set(v, {});
    else if (kind === "-:") {
      const { [v.id]: _, ...others } = picks;
      setPicks(others);
    }
  }

  async function save() {
    const named = changed.filter((v) => picks[v.id].name !== undefined);
    if (named.some((v) => !picks[v.id].name?.trim())) return flash("Type a name first.", true);
    // Two voices with one name become one person, so make sure that's meant.
    const asked: string[] = [];
    for (const v of named) {
      const name = picks[v.id].name!;
      if (asked.some((n) => same(n, name))) continue;
      asked.push(name);
      const others = voices.filter((o) => o.id !== v.id && same(now(o).name ?? "", name));
      if (!others.length) continue;
      const all = [v, ...others].map((o) => `Speaker ${o.id}`).sort();
      const sure = await ask(`${all.slice(0, -1).join(", ")} and ${all[all.length - 1]} would both be ${name.trim()}.`, {
        title: "Are they the same person?",
        kind: "info",
        okLabel: "Same person",
        cancelLabel: "Cancel",
      });
      if (!sure) return;
    }
    stop();
    setSaving(true);
    try {
      await invoke("name_voices", { id, picks: [...changed, ...guesses].map((v) => ({ id: v.id, ...now(v) })) });
      setPicks({});
      setTyping(null);
      onSaved(changed.length > 0);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setSaving(false);
    }
  }

  if (!voices.length) return <p className="muted">No voices were heard on the other side.</p>;
  // Everyone there is to pick from, with the names in use.
  const names = [...people];
  for (const v of voices) {
    for (const n of [v.name, picks[v.id]?.name]) {
      if (n?.trim() && typing !== v.id && !names.some((p) => same(p, n))) names.push(n);
    }
  }

  return (
    <div className="whos-who">
      <p className="muted">
        {data.guessed
          ? "Minutely guessed the names marked below. Change any that are wrong, then confirm."
          : "The voices on the other side of the call. Names you pick go in the transcript, and nothing changes them later."}
      </p>
      {voices.map((v) => {
        const pick = now(v);
        const touched = !!picks[v.id];
        const value =
          typing === v.id
            ? "t:"
            : pick.name
              ? `n:${names.find((n) => same(n, pick.name!)) ?? pick.name}`
              : pick.sameAs
                ? `s:${pick.sameAs}`
                : touched || v.source === "you"
                  ? "?:"
                  : "-:";
        return (
          <section key={v.id} className="voice">
            <div className="row">
              <span className={classes[v.label] ?? "speaker"}>{nameOf(v)}</span>
              {v.source === "guess" && !touched && <span className="guess">Guess</span>}
              <span className="muted">
                {touched
                  ? "not saved yet · "
                  : v.sameAs
                    ? `Speaker ${v.id}, same person · `
                    : v.source === "guess"
                      ? ""
                      : v.name && v.source
                        ? `${SOURCE[v.source]} · `
                        : ""}
                talked for {talked(v.seconds)}
              </span>
              <select value={value} disabled={busy || saving} aria-label={`Who is Speaker ${v.id}?`} onChange={(e) => choose(v, e.target.value)}>
                {!v.name && v.source !== "you" && <option value="-:">Who is this?</option>}
                {names.length > 0 && (
                  <optgroup label="People">
                    {names.map((n) => (
                      <option key={n} value={`n:${n}`}>
                        {n}
                      </option>
                    ))}
                  </optgroup>
                )}
                {voices.length > 1 && (
                  <optgroup label="Same person as">
                    {voices
                      // Not one that's already this person, unless it's the one picked.
                      .filter((o) => o.id !== v.id && (o.id === pick.sameAs || (!now(o).sameAs && person(o).id !== v.id)))
                      .map((o) => (
                        <option key={o.id} value={`s:${o.id}`}>
                          {now(o).name?.trim() ? `${now(o).name} (Speaker ${o.id})` : `Speaker ${o.id}`}
                        </option>
                      ))}
                  </optgroup>
                )}
                <option value="t:">Type a name…</option>
                <option value="?:">Not known</option>
              </select>
              {v.clip && (
                <button
                  title="Play a few seconds of this voice"
                  aria-label={playing === v.id ? "Stop" : `Play Speaker ${v.id}`}
                  onClick={() => (playing === v.id ? stop() : play(v))}
                >
                  {playing === v.id ? "■ Stop" : "▶ Play"}
                </button>
              )}
            </div>
            {v.source === "guess" && !touched && v.reason && <p className="why">{named(v.reason)}</p>}
            {typing === v.id && (
              <input
                type="text"
                autoFocus
                placeholder="Name"
                spellCheck={false}
                disabled={busy || saving}
                value={picks[v.id]?.name ?? ""}
                onChange={(e) => set(v, { name: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.nativeEvent.isComposing) save();
                  if (e.key === "Escape") choose(v, "-:");
                }}
              />
            )}
            <details key={v.name ? "named" : "unnamed"} open={!v.name && !v.sameAs}>
              <summary>What they said</summary>
              {v.lines.map((l) => (
                <p key={l.time} className="line" title={l.text}>
                  <span className="at">{l.time}</span>
                  {l.text}
                </p>
              ))}
            </details>
          </section>
        );
      })}
      <div className="row save">
        <button className="primary" disabled={!(changed.length || guesses.length) || busy || saving} onClick={save}>
          {saving
            ? "Saving…"
            : !guesses.length
              ? "Save"
              : changed.length
                ? "Save and confirm the rest"
                : guesses.length === 1
                  ? "Confirm name"
                  : "Confirm names"}
        </button>
        {changed.length > 0 && (
          <button
            disabled={saving}
            onClick={() => {
              setPicks({});
              setTyping(null);
            }}
          >
            Undo changes
          </button>
        )}
      </div>
    </div>
  );
}
