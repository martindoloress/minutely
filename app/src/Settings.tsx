import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, open } from "@tauri-apps/plugin-dialog";

/** settings.json, as `store::Settings` has it. Absent fields mean the default. */
type Prefs = {
  notesFolder?: string | null;
  userName?: string | null;
  template: string;
  model: string;
  hotkey: string;
  keepAudioDays: number;
};

type View = {
  settings: Prefs;
  defaultNotesFolder: string;
  defaultUserName: string;
  notesFolderInUse: string;
  notesFolderOverridden: boolean;
  userNameOverridden: boolean;
  models: string[];
  launchAtLogin: boolean | null;
  launchAtLoginNeedsApproval: boolean;
};

type Check = {
  id: string;
  name: string;
  state: "ok" | "problem" | "ask" | "unknown";
  detail: string;
  hint?: string | null;
  action?: string | null;
};

const MODEL_NAMES: Record<string, string> = {
  sonnet: "Sonnet (recommended)",
  opus: "Opus (slower, most careful)",
  haiku: "Haiku (fastest)",
};

/** "/Users/me/Documents/x" → "~/Documents/x". */
function tilde(path: string, home: string) {
  return home && path.startsWith(home + "/") ? "~" + path.slice(home.length) : path;
}

/** The home folder, from the default notes folder (~/Documents/Meeting Notes). */
function homeOf(view: View | null) {
  return view?.defaultNotesFolder.replace(/\/Documents\/Meeting Notes$/, "") ?? "";
}

// ---- Hotkeys: the global-shortcut plugin's "CmdOrCtrl+Shift+R" ↔ "⌘⇧R" ----

const SYMBOLS: Record<string, string> = {
  cmdorctrl: "⌘",
  commandorcontrol: "⌘",
  cmd: "⌘",
  command: "⌘",
  super: "⌘",
  ctrl: "⌃",
  control: "⌃",
  alt: "⌥",
  option: "⌥",
  shift: "⇧",
};

const KEY_NAMES: Record<string, string> = {
  Space: "Space",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backquote: "`",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};

function keyLabel(key: string) {
  const m = /^(?:Key|Digit)(.)$/.exec(key);
  if (m) return m[1];
  return KEY_NAMES[key] ?? key;
}

function showHotkey(hotkey: string) {
  return hotkey
    .split("+")
    .map((part) => SYMBOLS[part.toLowerCase()] ?? keyLabel(part))
    .join("");
}

/** A key press as a hotkey, or null while it's only modifiers or has no Cmd, Ctrl or Option. */
function hotkeyOf(e: KeyboardEvent): string | null {
  const code = e.code;
  if (/^(Meta|Control|Alt|Shift|OS)/.test(code)) return null;
  const key = /^Key[A-Z]$/.test(code)
    ? code.slice(3)
    : /^Digit\d$/.test(code)
      ? code.slice(5)
      : /^F\d{1,2}$/.test(code) || code in KEY_NAMES
        ? code
        : null;
  if (!key) return null;
  if (!e.metaKey && !e.ctrlKey && !e.altKey) return null;
  const parts = [];
  if (e.metaKey) parts.push("CmdOrCtrl");
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  parts.push(key);
  return parts.join("+");
}

function HotkeyField({ value, onChange }: { value: string; onChange: (hotkey: string) => void }) {
  const [recording, setRecording] = useState(false);
  useEffect(() => {
    if (!recording) return;
    function onKey(e: KeyboardEvent) {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecording(false);
        return;
      }
      const hotkey = hotkeyOf(e);
      if (hotkey) {
        setRecording(false);
        if (hotkey !== value) onChange(hotkey);
      }
    }
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [recording, value, onChange]);
  return (
    <div className="row">
      <kbd className={recording ? "recording" : ""}>{recording ? "Press the keys…" : showHotkey(value)}</kbd>
      <button onClick={() => setRecording(!recording)}>{recording ? "Cancel" : "Change…"}</button>
      {recording && <span className="hint">Use ⌘, ⌃ or ⌥ with a letter, number or F-key. Esc cancels.</span>}
    </div>
  );
}

// ---- Setup checks ----

const MARKS: Record<Check["state"], string> = { ok: "✓", problem: "✗", ask: "?", unknown: "–" };

/** The checks, run on show and whenever the window comes forward (e.g. back from System Settings). */
function Checks({ onResults }: { onResults?: (checks: Check[]) => void }) {
  const [checks, setChecks] = useState<Check[] | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const busy = useRef(false);

  const run = useCallback(
    async (askMicrophone = false) => {
      if (busy.current) return;
      busy.current = true;
      setRunning(true);
      try {
        const results = await invoke<Check[]>("run_checks", { askMicrophone });
        setChecks(results);
        setError("");
        onResults?.(results);
      } catch (e) {
        setError(String(e));
      } finally {
        busy.current = false;
        setRunning(false);
      }
    },
    [onResults],
  );

  useEffect(() => {
    run();
    const unlisten = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) run();
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [run]);

  async function act(action: string) {
    if (action === "allow-microphone") {
      run(true);
    } else {
      try {
        await invoke("open_system_settings", { action });
      } catch (e) {
        setError(String(e));
      }
    }
  }

  return (
    <div className="checks">
      {!checks && !error && <p className="muted">Checking…</p>}
      {checks?.map((c) => (
        <div key={c.id} className={`check ${c.state}`}>
          <span className="mark">{MARKS[c.state]}</span>
          <div>
            <div>
              <strong>{c.name}</strong> <span className="detail">{c.detail}</span>
            </div>
            {c.state !== "ok" && c.hint && <div className="hint selectable">{c.hint}</div>}
            {c.state !== "ok" && c.action && (
              <button className="small" onClick={() => act(c.action!)}>
                {c.action === "allow-microphone" ? "Allow…" : "Open System Settings"}
              </button>
            )}
          </div>
        </div>
      ))}
      {error && <p className="error">{error}</p>}
      <div className="row">
        <button onClick={() => run()} disabled={running}>
          {running ? "Checking…" : "Check again"}
        </button>
      </div>
    </div>
  );
}

// ---- Notes folder and name, shared by Settings and Setup ----

function FolderField({
  view,
  value,
  onChange,
}: {
  view: View;
  value: string | null | undefined;
  onChange: (folder: string | null) => void;
}) {
  const home = homeOf(view);
  async function choose() {
    const folder = await open({ directory: true, defaultPath: value || view.defaultNotesFolder, title: "Notes folder" });
    if (typeof folder === "string") onChange(folder === view.defaultNotesFolder ? null : folder);
  }
  return (
    <>
      <div className="row">
        <code className="path">{tilde(value || view.defaultNotesFolder, home)}</code>
        <button onClick={choose}>Choose…</button>
        {value && <button onClick={() => onChange(null)}>Use default</button>}
      </div>
      {view.notesFolderOverridden && (
        <p className="hint">
          MINUTELY_NOTES_DIR is set, so notes go to {tilde(view.notesFolderInUse, home)} for now.
        </p>
      )}
    </>
  );
}

/** A text field that saves when you leave it or press Return. */
function TextField({
  value,
  placeholder,
  onSave,
}: {
  value: string;
  placeholder?: string;
  onSave: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <input
      type="text"
      value={draft}
      placeholder={placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => draft !== value && onSave(draft)}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
}

// ---- The Settings window ----

export default function Settings() {
  const [view, setView] = useState<View | null>(null);
  const [templates, setTemplates] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState("");

  const load = useCallback(() => {
    invoke<View>("get_settings").then(setView, (e) => setError(String(e)));
  }, []);

  useEffect(() => {
    load();
    invoke<string[]>("list_templates").then(setTemplates, () => {});
    // Launch at login can change in System Settings.
    const unlisten = getCurrentWindow().onFocusChanged(({ payload: focused }) => focused && load());
    return () => {
      unlisten.then((f) => f());
    };
  }, [load]);

  async function save(change: Partial<Prefs>, what: string) {
    if (!view) return;
    try {
      const next = await invoke<View>("save_settings", { settings: { ...view.settings, ...change } });
      setView(next);
      setError("");
      setSaved(`${what} saved.`);
      setTimeout(() => setSaved((s) => (s === `${what} saved.` ? "" : s)), 2500);
    } catch (e) {
      setError(String(e));
    }
  }

  // Asks first when the new limit would delete audio straight away.
  async function saveKeepAudio(days: number) {
    if (!view) return;
    const count = days === view.settings.keepAudioDays ? 0 : await invoke<number>("audio_to_delete", { days });
    const meetings = count === 1 ? "1 meeting" : `${count} meetings`;
    const sure =
      count === 0 ||
      (await ask(`This deletes the audio of ${meetings} now. Their transcripts and notes stay.`, {
        title: "Delete old audio?",
        kind: "warning",
        okLabel: "Delete audio",
        cancelLabel: "Cancel",
      }));
    if (sure) save({ keepAudioDays: days }, "Audio");
    else setView({ ...view });
  }

  async function setLogin(enabled: boolean) {
    try {
      setView(await invoke<View>("set_launch_at_login", { enabled }));
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }

  if (!view) return <main className="settings">{error ? <p className="error">{error}</p> : <p className="muted">Loading…</p>}</main>;
  const s = view.settings;
  const templateChoices = templates.includes(s.template) ? templates : [s.template, ...templates];

  return (
    <main className="settings">
      <h1>Settings</h1>
      <section className="form">
        <label>Notes folder</label>
        <div>
          <FolderField view={view} value={s.notesFolder} onChange={(f) => save({ notesFolder: f }, "Notes folder")} />
          <p className="hint">New notes go here. Notes already written stay where they are and still open.</p>
        </div>

        <label>Your name</label>
        <div>
          <TextField
            value={s.userName ?? ""}
            placeholder={view.defaultUserName}
            onSave={(v) => save({ userName: v || null }, "Name")}
          />
          <p className="hint">
            Used in the notes in place of “Me”.
            {view.userNameOverridden && " MINUTELY_USER_NAME is set, so that wins for now."}
          </p>
        </div>

        <label>Template</label>
        <select value={s.template} onChange={(e) => save({ template: e.target.value }, "Template")}>
          {templateChoices.map((t) => (
            <option key={t} value={t}>
              {t}
            </option>
          ))}
        </select>

        <label>Model</label>
        <select value={s.model} onChange={(e) => save({ model: e.target.value }, "Model")}>
          {view.models.map((m) => (
            <option key={m} value={m}>
              {MODEL_NAMES[m] ?? m}
            </option>
          ))}
        </select>

        <label>Record hotkey</label>
        <HotkeyField value={s.hotkey} onChange={(hotkey) => save({ hotkey }, "Hotkey")} />

        <label>Launch at login</label>
        <div>
          <label className="toggle">
            <input
              type="checkbox"
              checked={!!view.launchAtLogin}
              disabled={view.launchAtLogin === null}
              onChange={(e) => setLogin(e.target.checked)}
            />{" "}
            Open Minutely when you log in
          </label>
          {view.launchAtLogin === null && <p className="hint">Only in the built app, not a development build.</p>}
          {view.launchAtLoginNeedsApproval && (
            <p className="hint">
              Turned off under System Settings → General → Login Items.{" "}
              <button className="small" onClick={() => invoke("open_system_settings", { action: "login-items" })}>
                Open Login Items
              </button>
            </p>
          )}
        </div>

        <label>Keep audio for</label>
        <div>
          <div className="row">
            <TextField
              value={String(s.keepAudioDays)}
              onSave={(v) => {
                const days = Number.parseInt(v, 10);
                if (Number.isFinite(days) && days >= 0) saveKeepAudio(days);
                else setView({ ...view });
              }}
            />
            <span>days</span>
          </div>
          <p className="hint">
            {s.keepAudioDays === 0
              ? "Audio is kept for ever."
              : "After that the recordings are deleted for good, unless a meeting has no transcript yet; transcripts and notes stay. 0 keeps audio for ever."}
          </p>
        </div>
      </section>
      <p className={error ? "error" : "message"}>{error || saved || " "}</p>

      <h2>Setup</h2>
      <Checks />
    </main>
  );
}

// ---- The first-run window ----

export function Setup() {
  const [view, setView] = useState<View | null>(null);
  const [draft, setDraft] = useState<Prefs | null>(null);
  const [error, setError] = useState("");
  const [problems, setProblems] = useState(0);

  useEffect(() => {
    invoke<View>("get_settings").then(
      (v) => {
        setView(v);
        setDraft(v.settings);
      },
      (e) => setError(String(e)),
    );
  }, []);

  const onResults = useCallback((checks: Check[]) => setProblems(checks.filter((c) => c.state === "problem").length), []);

  async function finish() {
    try {
      await invoke("finish_setup", { settings: draft });
    } catch (e) {
      setError(String(e));
    }
  }

  if (!view || !draft) return <main className="settings">{error ? <p className="error">{error}</p> : <p className="muted">Loading…</p>}</main>;

  return (
    <main className="settings">
      <h1>Welcome to Minutely</h1>
      <p>
        Minutely records your side and the call's side on this Mac, transcribes them here, and has Claude Code write
        the notes. Audio never leaves the laptop.
      </p>

      <section className="form">
        <label>Your name</label>
        <div>
          <input
            type="text"
            value={draft.userName ?? ""}
            placeholder={view.defaultUserName}
            onChange={(e) => setDraft({ ...draft, userName: e.target.value })}
          />
          <p className="hint">Used in the notes in place of “Me”.</p>
        </div>

        <label>Notes folder</label>
        <FolderField view={view} value={draft.notesFolder} onChange={(f) => setDraft({ ...draft, notesFolder: f })} />
      </section>

      <h2>Checks</h2>
      <Checks onResults={onResults} />

      {error && <p className="error">{error}</p>}
      <div className="row done">
        {problems > 0 && (
          <span className="hint">
            {problems === 1 ? "One thing needs" : `${problems} things need`} fixing first. You can finish later from
            Settings.
          </span>
        )}
        <button className="primary" onClick={finish}>
          {problems > 0 ? "Finish later" : "Start using Minutely"}
        </button>
      </div>
      <p className="hint">The menu-bar icon records ({showHotkey(draft.hotkey)} too), and opens your notes and these settings.</p>
    </main>
  );
}
