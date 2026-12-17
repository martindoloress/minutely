import { useCallback, useEffect, useRef, useState } from "react";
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
  /** A recording of a Teams call stops a minute after the call ends. */
  stopWithCall: boolean;
  /** Tell speakers apart. */
  diarize: boolean;
  /** Read names from Teams. Needs Accessibility. */
  teamsNames: boolean;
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
              <strong>{c.name}</strong> <span className="detail">{c.detail}</span>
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
      <p className="hint">
        Lets Claude search and read your meetings when you ask it about them. Nothing leaves the laptop until you do.
      </p>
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

        <label>Calendar</label>
        <div>
          <label className="toggle">
            <input
              type="checkbox"
              checked={s.useCalendar ?? !!view.calendarConnected}
              onChange={(e) => save({ useCalendar: e.target.checked }, "Calendar")}
            />{" "}
            Use my calendar
          </label>
          <p className="hint">
            A recording takes the title of the calendar meeting it's in, found through Claude's Microsoft 365
            connector. The scratchpad shows it, with Change if it's the wrong one.
            {view.calendarConnected === false &&
              " Microsoft 365 isn't connected in Claude yet: connect it in claude.ai, Settings → Connectors."}
          </p>
        </div>

        <label>Teams calls</label>
        <div>
          <label className="toggle">
            <input
              type="checkbox"
              checked={s.askToRecord}
              onChange={(e) => save({ askToRecord: e.target.checked }, "Teams calls")}
            />{" "}
            Ask to record when I join a Teams call
          </label>
          <p className="hint">
            A notification with Record when Teams starts using your mic, named after the calendar meeting when there
            is one.
          </p>
          {(s.useCalendar ?? !!view.calendarConnected) && (
            <>
              <label className="toggle">
                <input
                  type="checkbox"
                  checked={s.startAutomatically}
                  onChange={(e) => save({ startAutomatically: e.target.checked }, "Start automatically")}
                />{" "}
                Start automatically
              </label>
              <p className="hint">
                Joining a Teams meeting that's on your calendar starts recording without asking. A notification
                reminds you to tell everyone, with Stop. Calls that aren't on the calendar still ask.
              </p>
            </>
          )}
          <label className="toggle">
            <input
              type="checkbox"
              checked={s.stopWithCall}
              onChange={(e) => save({ stopWithCall: e.target.checked }, "Teams calls")}
            />{" "}
            Stop when the call ends
          </label>
          <p className="hint">
            A recording of a Teams call stops a minute after you leave, so dropping out and joining again doesn't end
            it. Recordings that aren't of a Teams call carry on until you stop them, or after 10 minutes of silence.
          </p>
        </div>

        <label>Who said what</label>
        <div>
          <label className="toggle">
            <input type="checkbox" checked={s.diarize} onChange={(e) => save({ diarize: e.target.checked }, "Who said what")} />{" "}
            Tell speakers apart
          </label>
          <p className="hint">
            The transcript shows who is talking on the other side, instead of putting everyone under "Others". It
            happens on this Mac, and needs the speaker separation model under Setup.
          </p>
          <label className="toggle">
            <input
              type="checkbox"
              checked={s.teamsNames}
              disabled={!s.diarize}
              onChange={(e) => save({ teamsNames: e.target.checked }, "Who said what")}
            />{" "}
            Read names from Teams
          </label>
          <p className="hint">
            While you record, Minutely notes whose Teams tile lights up as they speak. It needs Accessibility, under
            Setup. Name anyone it misses in the meeting's Who's who tab.
          </p>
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
      <Checks onResults={load} />

      <h2>Claude</h2>
      <ClaudeConnections home={homeOf(view)} />

      <h2>Logs</h2>
      <CollectLogs home={homeOf(view)} />

      <h2>About</h2>
      <About />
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
    <div>
      <p>Minutely {version}</p>
      <p className="hint">
        Speakers are told apart by {link("https://github.com/FluidInference/FluidAudio", "FluidAudio")} (Apache 2.0),
        with {link("https://huggingface.co/FluidInference/speaker-diarization-coreml", "models")} from pyannote,
        WeSpeaker and BUT Speech@FIT, converted to Core ML by Fluid Inference (
        {link("https://creativecommons.org/licenses/by/4.0/", "CC BY 4.0")}).
      </p>
      <p className="hint">
        Speech becomes text with {link("https://github.com/ggml-org/whisper.cpp", "whisper.cpp")}, OpenAI's Whisper
        and Silero VAD (MIT).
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
    <div>
      <p className="hint">
        Copies the app's log and the logs of your last 5 meetings into one folder, to send with a problem report. It
        leaves out the audio, transcripts, bullets and notes.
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

        {view.launchAtLogin !== null && (
          <>
            <label>Launch at login</label>
            <div>
              <label className="toggle">
                <input type="checkbox" checked={login} onChange={(e) => setLogin(e.target.checked)} /> Open Minutely
                when you log in
              </label>
              <p className="hint">So it's in the menu bar, ready to record, whenever your Mac is on.</p>
              {view.launchAtLoginNeedsApproval && (
                <p className="hint">
                  Turned off under System Settings → General → Login Items.{" "}
                  <button className="small" onClick={() => invoke("open_system_settings", { action: "login-items" })}>
                    Open Login Items
                  </button>
                </p>
              )}
            </div>
          </>
        )}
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
