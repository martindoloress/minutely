import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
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
  /** "Use my calendar". Absent: on when Microsoft 365 is connected. */
  useCalendar?: boolean | null;
  /** Ask to record when I join a Teams call. */
  askToRecord: boolean;
  /** A Teams meeting on the calendar starts recording when you join. */
  startAutomatically: boolean;
  /** A recording of a Teams call stops a few seconds after the call ends. */
  stopWithCall: boolean;
  /** Tell speakers apart. */
  diarize: boolean;
  /** Read names from Teams. Needs Accessibility. */
  teamsNames: boolean;
  /** Hold the dictation hotkey, speak, and the text is pasted at the cursor. */
  dictation: boolean;
  dictationHotkey: string;
  /** Names and terms whisper should spell right. */
  dictationVocabulary: string[];
  /** Claude tidies the text before it's pasted. */
  dictationPolish: boolean;
  /** The pill shows what's been heard so far. */
  dictationCaption: boolean;
  /** The windows' look: follow the Mac, or always light or dark. */
  appearance?: "system" | "light" | "dark";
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
  /** From the last setup checks; null before they've run. */
  calendarConnected: boolean | null;
  /** A setup check was failing when they last ran. */
  setupFailing: boolean;
};

type Check = {
  id: string;
  name: string;
  state: "ok" | "problem" | "ask" | "unknown";
  detail: string;
  hint?: string | null;
  action?: string | null;
  /** For the download-models action: bytes to download. */
  download_bytes?: number | null;
};

/** models.rs's Status: the model download, shared by every window. */
type Download =
  | { state: "idle" }
  | { state: "running"; name: string; bytes: number; total: number }
  | { state: "failed"; message: string }
  | { state: "done" };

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

// ---- The layout: groups of rows between hairlines, each a label with its control on the right ----

/** The paper runs under a see-through title bar (settings.rs): this strip moves the window. */
function Head({ title, children }: { title?: string; children?: ReactNode }) {
  return (
    <header className={`head${title ? "" : " bare"}`}>
      <div className="title" data-tauri-drag-region>
        {title}
      </div>
      {children}
    </header>
  );
}

function Group({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="group">
      {title && <h2>{title}</h2>}
      {children}
    </section>
  );
}

/** Keep notes for what the label can't say, or for something that needs doing. The guide has the rest. */
function Row({ label, note, children }: { label: string; note?: ReactNode; children?: ReactNode }) {
  return (
    <div className="item">
      <div className="text">
        {label}
        {note && <div className="hint">{note}</div>}
      </div>
      <div className="control">{children}</div>
    </div>
  );
}

function Toggle({
  label,
  note,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  note?: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <label className={`item${disabled ? " off" : ""}`}>
      <div className="text">
        {label}
        {note && <div className="hint">{note}</div>}
      </div>
      <input
        type="checkbox"
        role="switch"
        className="switch"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
    </label>
  );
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

/** "CmdOrCtrl+Shift+R" → ["⌘", "⇧", "R"]. */
function hotkeyKeys(hotkey: string) {
  return hotkey.split("+").map((part) => SYMBOLS[part.toLowerCase()] ?? keyLabel(part));
}

export function showHotkey(hotkey: string) {
  return hotkeyKeys(hotkey).join("");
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

function HotkeyRow({
  label = "Record hotkey",
  value,
  onChange,
}: {
  label?: string;
  value: string;
  onChange: (hotkey: string) => void;
}) {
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
    <Row label={label} note={recording && "Use ⌘, ⌃ or ⌥ with a letter, number or F-key. Esc cancels."}>
      <span className="keys" aria-label={recording ? undefined : showHotkey(value)}>
        {recording ? (
          <kbd className="recording">Press the keys…</kbd>
        ) : (
          hotkeyKeys(value).map((key, i) => <kbd key={i}>{key}</kbd>)
        )}
      </span>
      <button onClick={() => setRecording(!recording)}>{recording ? "Cancel" : "Change…"}</button>
    </Row>
  );
}

// ---- Setup checks ----

const MARKS: Record<Check["state"], string> = { ok: "✓", problem: "✗", ask: "?", unknown: "–" };

function size(bytes: number) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1e6)).toLocaleString()} MB`;
}

/** Downloads the models the checks found missing, with progress and Cancel. */
function ModelDownload({ checks, onDone }: { checks: Check[]; onDone: () => void }) {
  const [download, setDownload] = useState<Download>({ state: "idle" });
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<Download>("model_download_status").then(setDownload, () => {});
    const unlisten = listen<Download>("model-download", ({ payload }) => {
      setDownload(payload);
      if (payload.state === "done") onDone();
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [onDone]);

  async function call(command: string) {
    try {
      await invoke(command);
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }

  const missing = checks.filter((c) => c.action === "download-models");
  if (download.state !== "running" && missing.length === 0) return null;
  if (download.state === "running") {
    return (
      <div className="download">
        <div>
          {download.total
            ? `Downloading the ${download.name.startsWith("Whisper") ? download.name : download.name.toLowerCase()}: ${Math.round(download.bytes / 1e6).toLocaleString()} of ${Math.round(download.total / 1e6).toLocaleString()} MB`
            : "Starting the download…"}
        </div>
        <div className="row">
          <progress value={download.bytes} max={download.total || 1} />
          <button onClick={() => call("cancel_model_download")}>Cancel</button>
        </div>
        <p className="hint">You can close this window; the download carries on while Minutely is open.</p>
      </div>
    );
  }
  const bytes = missing.reduce((n, c) => n + (c.download_bytes ?? 0), 0);
  return (
    <div className="download">
      {download.state === "failed" && <p className="error selectable">{download.message}</p>}
      {error && <p className="error">{error}</p>}
      <div className="row">
        <button className="primary" onClick={() => call("download_models")}>
          {download.state === "failed" ? "Try again" : missing.length > 1 ? "Download the models" : "Download"}
        </button>
        <span className="hint">
          {size(bytes)} from Hugging Face{bytes > 100e6 ? ", a few minutes on a fast connection" : ""}.
        </span>
      </div>
    </div>
  );
}

/** The checks, run on show and whenever the window comes forward (e.g. back from System Settings). */
function Checks({ onResults }: { onResults?: (checks: Check[]) => void }) {
  const [checks, setChecks] = useState<Check[] | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const busy = useRef(false);

  const run = useCallback(
    async (ask: "microphone" | "accessibility" | null = null) => {
      if (busy.current) return;
      busy.current = true;
      setRunning(true);
      try {
        const results = await invoke<Check[]>("run_checks", { ask });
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

  const rerun = useCallback(() => run(), [run]);

  async function act(action: string) {
    if (action === "allow-microphone") {
      run("microphone");
    } else {
      try {
        // macOS's prompt puts Minutely in the list; the switch is in System Settings.
        if (action === "allow-accessibility") await run("accessibility");
        await invoke("open_system_settings", { action: action === "allow-accessibility" ? "accessibility-settings" : action });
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
              <strong>{c.name}</strong>{" "}
              <span className="detail">{c.state === "ok" && c.detail.includes("/models/") ? "Installed" : c.detail}</span>
            </div>
            {c.state !== "ok" && c.hint && c.action !== "download-models" && (
              <div className="hint selectable">{c.hint}</div>
            )}
            {c.state !== "ok" && c.action && c.action !== "download-models" && (
              <button className="small" onClick={() => act(c.action!)}>
                {c.action.startsWith("allow-") ? "Allow…" : "Open System Settings"}
              </button>
            )}
          </div>
        </div>
      ))}
      {checks && <ModelDownload checks={checks} onDone={rerun} />}
      {error && <p className="error">{error}</p>}
      <div className="row">
        <button onClick={() => run()} disabled={running}>
          {running ? "Checking…" : "Check again"}
        </button>
      </div>
    </div>
  );
}

// ---- Connect to Claude (connect.rs) ----

type Client = { installed: boolean; connectedTo: string | null; problem: string | null };
type Connections = { server: string; serverProblem: string | null; desktop: Client; code: Client };

const CLIENTS = [
  { id: "desktop", name: "Claude Desktop", after: "Quit Claude Desktop (⌘Q) and open it again to use it." },
  { id: "code", name: "Claude Code", after: "Start a new Claude Code session to use it; sessions already open don't see it." },
] as const;

/** Registers minutely-mcp with Claude Desktop and Claude Code, so Claude can search your meetings. */
function ClaudeConnections({ home }: { home: string }) {
  const [view, setView] = useState<Connections | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");

  const load = useCallback(() => {
    invoke<Connections>("claude_connections").then(setView, (e) => setError(String(e)));
  }, []);

  useEffect(() => {
    load();
    const unlisten = getCurrentWindow().onFocusChanged(({ payload: focused }) => focused && load());
    return () => {
      unlisten.then((f) => f());
    };
  }, [load]);

  async function connect(client: (typeof CLIENTS)[number]) {
    setBusy(client.id);
    try {
      setView(await invoke<Connections>("connect_claude", { client: client.id }));
      setError("");
      setMessage(`Connected to ${client.name}. ${client.after}`);
    } catch (e) {
      setError(String(e));
      setMessage("");
    } finally {
      setBusy("");
    }
  }

  if (!view) return error ? <p className="error">{error}</p> : <p className="muted">Checking…</p>;
  return (
    <div className="checks">
      <p className="hint">Lets Claude search and read your meetings, only when you ask it about them.</p>
      {CLIENTS.map((client) => {
        const c = view[client.id];
        if (client.id === "code" && !c.installed && !c.connectedTo) return null;
        const ours = c.connectedTo === view.server;
        const state = c.problem ? "problem" : ours ? "ok" : c.connectedTo ? "ask" : "unknown";
        const detail = c.problem
          ? "Can't read its settings"
          : ours
            ? "Connected"
            : c.connectedTo
              ? "Connected to another copy of Minutely"
              : !c.installed
                ? "Not installed"
                : "Not connected";
        return (
          <div key={client.id} className={`check ${state}`}>
            <span className="mark">{ours ? "✓" : c.problem ? "✗" : "–"}</span>
            <div>
              <div>
                <strong>{client.name}</strong> <span className="detail">{detail}</span>
              </div>
              {c.problem && <div className="hint selectable">{c.problem}</div>}
              {c.connectedTo && !ours && <div className="hint selectable">{tilde(c.connectedTo, home)}</div>}
              {!ours && !c.problem && c.installed && (
                <button
                  className="small"
                  disabled={!!busy || !!view.serverProblem}
                  onClick={() => connect(client)}
                >
                  {busy === client.id ? "Connecting…" : c.connectedTo ? "Update" : "Add"}
                </button>
              )}
            </div>
          </div>
        );
      })}
      {view.serverProblem && <p className="hint">{view.serverProblem}</p>}
      {error && <p className="error selectable">{error}</p>}
      {message && <p className="message">{message}</p>}
    </div>
  );
}

// ---- Notes folder and name, shared by Settings and Setup ----

function FolderRow({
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
    <Row
      label="Notes folder"
      note={
        <>
          <span className="path">{tilde(value || view.defaultNotesFolder, home)}</span>
          {view.notesFolderOverridden && (
            <div>MINUTELY_NOTES_DIR is set, so notes go to {tilde(view.notesFolderInUse, home)} for now.</div>
          )}
        </>
      }
    >
      {value && <button onClick={() => onChange(null)}>Use default</button>}
      <button onClick={choose}>Choose…</button>
    </Row>
  );
}

/** Launch at login was turned off in System Settings, so only the switch there can turn it on. */
function LoginItemsNote() {
  return (
    <>
      Turned off in System Settings.{" "}
      <button className="link" onClick={() => invoke("open_system_settings", { action: "login-items" })}>
        Open Login Items
      </button>
    </>
  );
}

/** One entry a line, saved when you leave the box. Blank lines are dropped. */
function LinesField({
  id,
  value,
  placeholder,
  onSave,
}: {
  id?: string;
  value: string[];
  placeholder?: string;
  onSave: (value: string[]) => void;
}) {
  const joined = value.join("\n");
  const [draft, setDraft] = useState(joined);
  useEffect(() => setDraft(joined), [joined]);
  return (
    <textarea
      id={id}
      className="lines"
      rows={5}
      value={draft}
      placeholder={placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => {
        if (draft === joined) return;
        onSave(draft.split("\n").map((l) => l.trim()).filter(Boolean));
      }}
    />
  );
}

/** A text field that saves when you leave it or press Return. */
function TextField({
  value,
  placeholder,
  short,
  onSave,
}: {
  value: string;
  short?: boolean;
  placeholder?: string;
  onSave: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <input
      type="text"
      className={short ? "short" : undefined}
      value={draft}
      placeholder={placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => draft !== value && onSave(draft)}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
}

// ---- The Settings window ----

const TABS = [
  { id: "general", name: "General" },
  { id: "calls", name: "Calls" },
  { id: "dictation", name: "Dictation" },
  { id: "setup", name: "Setup" },
  { id: "about", name: "About" },
] as const;
type Tab = (typeof TABS)[number]["id"];

export default function Settings() {
  // Null until something picks one: General, or Setup when it needs attention.
  const [picked, setTab] = useState<Tab | null>(null);
  const [checks, setChecks] = useState<Check[]>([]);
  const [view, setView] = useState<View | null>(null);
  const [templates, setTemplates] = useState<string[]>([]);
  const [error, setError] = useState("");

  const load = useCallback(() => {
    invoke<View>("get_settings").then(
      (v) => {
        setView(v);
        setTab((tab) => tab ?? (v.setupFailing ? "setup" : "general"));
      },
      (e) => setError(String(e)),
    );
  }, []);

  const onChecks = useCallback(
    (results: Check[]) => {
      setChecks(results);
      load();
    },
    [load],
  );

  // "Finish setup…" in the menu, when this window is already there.
  useEffect(() => {
    const unlisten = listen<Tab>("settings-tab", ({ payload }) => setTab(payload));
    return () => {
      unlisten.then((f) => f());
    };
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

  async function save(change: Partial<Prefs>) {
    if (!view) return;
    try {
      const next = await invoke<View>("save_settings", { settings: { ...view.settings, ...change } });
      setView(next);
      setError("");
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
    if (sure) save({ keepAudioDays: days });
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

  if (!view)
    return (
      <main className="settings">
        <Head title="Settings" />
        <div className="page">{error ? <p className="error">{error}</p> : <p className="muted">Loading…</p>}</div>
      </main>
    );
  const s = view.settings;
  const templateChoices = templates.includes(s.template) ? templates : [s.template, ...templates];

  const tab = picked ?? "general";
  const calendar = s.useCalendar ?? !!view.calendarConnected;
  const needs = (action: string, id: string) => checks.some((c) => c.id === id && c.state !== "ok" && c.action === action);
  const toSetup = (
    <button className="link" onClick={() => setTab("setup")}>
      Open Setup
    </button>
  );

  return (
    <main className="settings">
      <Head title="Settings">
        <nav className="tabs" role="tablist">
          {TABS.map(({ id, name }) => (
            <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>
              {name}
              {id === "setup" && checks.some((c) => c.state === "problem") && (
                <span className="dot" role="img" aria-label="Needs attention" />
              )}
            </button>
          ))}
        </nav>
      </Head>
      <div className="page">
        {error && <p className="error">{error}</p>}

        {tab === "general" && (
          <>
            <Group>
              <Row
                label="Your name in the notes"
                note={view.userNameOverridden && "MINUTELY_USER_NAME is set, so that wins for now."}
              >
                <TextField
                  value={s.userName ?? ""}
                  placeholder={view.defaultUserName}
                  onSave={(v) => save({ userName: v || null })}
                />
              </Row>
              <Toggle
                label="Open at login"
                note={
                  view.launchAtLogin === null ? (
                    "Only in the built app."
                  ) : view.launchAtLoginNeedsApproval ? (
                    <LoginItemsNote />
                  ) : null
                }
                checked={!!view.launchAtLogin}
                disabled={view.launchAtLogin === null}
                onChange={setLogin}
              />
            </Group>

            <Group title="Recordings">
              <HotkeyRow value={s.hotkey} onChange={(hotkey) => save({ hotkey })} />
              <Row
                label="Keep audio for"
                note={s.keepAudioDays === 0 ? "Audio is kept for ever." : "Notes and transcripts are always kept. 0 keeps audio too."}
              >
                <TextField
                  short
                  value={String(s.keepAudioDays)}
                  onSave={(v) => {
                    const days = Number.parseInt(v, 10);
                    if (Number.isFinite(days) && days >= 0) saveKeepAudio(days);
                    else setView({ ...view });
                  }}
                />
                <span>days</span>
              </Row>
            </Group>

            <Group title="Notes">
              <FolderRow view={view} value={s.notesFolder} onChange={(f) => save({ notesFolder: f })} />
              <Row label="Template">
                <select value={s.template} onChange={(e) => save({ template: e.target.value })}>
                  {templateChoices.map((t) => (
                    <option key={t} value={t}>
                      {t}
                    </option>
                  ))}
                </select>
              </Row>
              <Row label="Claude model">
                <select value={s.model} onChange={(e) => save({ model: e.target.value })}>
                  {view.models.map((m) => (
                    <option key={m} value={m}>
                      {MODEL_NAMES[m] ?? m}
                    </option>
                  ))}
                </select>
              </Row>
            </Group>

            <Group title="Appearance">
              <Row label="Look">
                <select
                  value={s.appearance ?? "system"}
                  onChange={(e) => save({ appearance: e.target.value as Prefs["appearance"] })}
                >
                  <option value="system">System</option>
                  <option value="light">Light</option>
                  <option value="dark">Dark</option>
                </select>
              </Row>
            </Group>
          </>
        )}

        {tab === "dictation" && (
          <>
            <Group>
              <Toggle
                label="Dictation"
                note={`Hold ${showHotkey(s.dictationHotkey)}, speak and let go to type it where the cursor is. Press twice for hands-free; Esc cancels.`}
                checked={s.dictation}
                onChange={(dictation) => save({ dictation })}
              />
              <HotkeyRow
                label="Dictation hotkey"
                value={s.dictationHotkey}
                onChange={(dictationHotkey) => save({ dictationHotkey })}
              />
              <Toggle
                label="Show words as you speak"
                note="Above the pill, so you can check them before they're pasted."
                checked={s.dictationCaption}
                onChange={(dictationCaption) => save({ dictationCaption })}
              />
              <Toggle
                label="Polish with Claude"
                note="Tidies what you said before it's pasted. Slower, and the text goes to Claude."
                checked={s.dictationPolish}
                onChange={(dictationPolish) => save({ dictationPolish })}
              />
            </Group>

            <Group title="Vocabulary">
              <label className="label" htmlFor="vocabulary">
                Names and terms to spell right, one a line.
              </label>
              <LinesField
                id="vocabulary"
                value={s.dictationVocabulary}
                placeholder={"Priya Shah\nAltus"}
                onSave={(dictationVocabulary) => save({ dictationVocabulary })}
              />
            </Group>

            <div className="panel">
              <div>
                <div className="name">Your dictations</div>
                <div className="hint">The last 20, to copy again. Also in the menu bar, under Dictations.</div>
              </div>
              <button onClick={() => invoke("open_dictations")}>Open Dictations</button>
            </div>
          </>
        )}

        {tab === "calls" && (
          <>
            <Group title="Calendar">
              <Toggle
                label="Use my calendar"
                note={
                  view.calendarConnected === false
                    ? "Connect Microsoft 365 first: claude.ai, Settings → Connectors."
                    : "Names each recording after its meeting."
                }
                checked={calendar}
                onChange={(on) => save({ useCalendar: on })}
              />
            </Group>

            <Group title="Teams calls">
              <Toggle
                label="Ask to record when I join"
                checked={s.askToRecord}
                onChange={(on) => save({ askToRecord: on })}
              />
              {calendar && (
                <Toggle
                  label="Start automatically"
                  note="Only for meetings on my calendar."
                  checked={s.startAutomatically}
                  onChange={(on) => save({ startAutomatically: on })}
                />
              )}
              <Toggle
                label="Stop when the call ends"
                checked={s.stopWithCall}
                onChange={(on) => save({ stopWithCall: on })}
              />
            </Group>

            <Group title="Who said what">
              <Toggle
                label="Tell speakers apart"
                note={s.diarize && needs("download-models", "voices-model") && <>Needs a small download. {toSetup}</>}
                checked={s.diarize}
                onChange={(on) => save({ diarize: on })}
              />
              <Toggle
                label="Read names from Teams"
                note={
                  s.diarize && s.teamsNames && needs("allow-accessibility", "teams-names") && (
                    <>Needs Accessibility. {toSetup}</>
                  )
                }
                checked={s.teamsNames}
                disabled={!s.diarize}
                onChange={(on) => save({ teamsNames: on })}
              />
            </Group>
          </>
        )}

        {/* Always there, so the checks run whichever tab is open. The key runs them again when what they check changes. */}
        <div hidden={tab !== "setup"}>
          <Group title="Checks">
            <Checks key={`${s.diarize} ${s.teamsNames}`} onResults={onChecks} />
          </Group>
          <Group title="Ask Claude about your meetings">
            <ClaudeConnections home={homeOf(view)} />
          </Group>
        </div>

        {tab === "about" && (
          <>
            <Group>
              <About />
            </Group>
            <Group title="Report a problem">
              <CollectLogs home={homeOf(view)} />
            </Group>
          </>
        )}
      </div>
    </main>
  );
}

// ---- Version and credits. The voice models' licence (CC BY 4.0) asks for them in the app. ----

function About() {
  const [version, setVersion] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    getVersion().then(setVersion, () => {});
  }, []);
  const link = (url: string, text: string) => (
    <a href={url} target="_blank" rel="noreferrer">
      {text}
    </a>
  );
  return (
    <div className="pad about">
      <p className="name">
        Minutely <span className="version">{version}</span>
      </p>
      <p className="hint">
        Speakers are told apart by {link("https://github.com/FluidInference/FluidAudio", "FluidAudio")} (Apache 2.0),
        with {link("https://huggingface.co/FluidInference/speaker-diarization-coreml", "models")} from pyannote,
        WeSpeaker and BUT Speech@FIT, converted to Core ML by Fluid Inference (
        {link("https://creativecommons.org/licenses/by/4.0/", "CC BY 4.0")}).
      </p>
      <p className="hint">
        Speech becomes text, in meetings and dictation, with{" "}
        {link("https://github.com/ggml-org/whisper.cpp", "whisper.cpp")}, OpenAI's Whisper and Silero VAD (MIT).
        Licences lists the libraries inside them.
      </p>
      <p className="hint">
        Set in {link("https://github.com/productiontype/Newsreader", "Newsreader")} and{" "}
        {link("https://github.com/JetBrains/JetBrainsMono", "JetBrains Mono")} (
        {link("https://openfontlicense.org", "SIL Open Font License 1.1")}).
      </p>
      <div className="row">
        <button onClick={() => invoke("open_licences").then(() => setError(""), (e) => setError(String(e)))}>
          Licences
        </button>
      </div>
      {error && <p className="error">{error}</p>}
    </div>
  );
}

// ---- Logs to send with a problem report ----

function CollectLogs({ home }: { home: string }) {
  const [busy, setBusy] = useState(false);
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");

  async function collect() {
    setBusy(true);
    setError("");
    try {
      setFolder(await invoke<string>("collect_logs"));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="pad">
      <p className="hint">
        Puts the app's log and your last 5 meetings' logs in a folder to send. No audio, transcripts, bullets or
        notes.
      </p>
      <div className="row">
        <button onClick={collect} disabled={busy}>
          {busy ? "Collecting…" : "Collect logs"}
        </button>
        {folder && <span className="hint">Saved in {tilde(folder, home)}</span>}
      </div>
      {error && <p className="error">{error}</p>}
    </div>
  );
}

// ---- The first-run window ----

export function Setup() {
  const [view, setView] = useState<View | null>(null);
  const [draft, setDraft] = useState<Prefs | null>(null);
  const [error, setError] = useState("");
  const [problems, setProblems] = useState(0);
  const [login, setLogin] = useState(true);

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
      // null: a development build, where launch at login isn't available.
      if (view && view.launchAtLogin !== null && login !== view.launchAtLogin) {
        const next = await invoke<View>("set_launch_at_login", { enabled: login });
        setView(next);
        // Turned off in System Settings: say so, and the next click finishes.
        if (next.launchAtLoginNeedsApproval) return;
      }
      await invoke("finish_setup", { settings: draft });
    } catch (e) {
      setError(String(e));
    }
  }

  if (!view || !draft)
    return (
      <main className="settings">
        <Head />
        <div className="page">{error ? <p className="error">{error}</p> : <p className="muted">Loading…</p>}</div>
      </main>
    );

  return (
    <main className="settings">
      <Head />
      <div className="page">
        <h1>Welcome to Minutely</h1>
        <p className="lead">
          Minutely records your side and the call's side on this Mac, transcribes them here, and has Claude Code write
          the notes. Audio never leaves the laptop.
        </p>

        <Group>
          <Row label="Your name in the notes">
            <input
              type="text"
              value={draft.userName ?? ""}
              placeholder={view.defaultUserName}
              onChange={(e) => setDraft({ ...draft, userName: e.target.value })}
            />
          </Row>
          <FolderRow view={view} value={draft.notesFolder} onChange={(f) => setDraft({ ...draft, notesFolder: f })} />
          {view.launchAtLogin !== null && (
            <Toggle
              label="Open at login"
              note={view.launchAtLoginNeedsApproval ? <LoginItemsNote /> : "So it's ready to record whenever your Mac is on."}
              checked={login}
              onChange={setLogin}
            />
          )}
        </Group>

        <Group title="Checks">
          <Checks onResults={onResults} />
        </Group>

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
      </div>
    </main>
  );
}
