# Milestone 3: Tray app (the MVP)

Plan for milestone 3 of [scope.md](scope.md). Builds on the `notes` CLI from [milestone 1](milestone-1.md) and [milestone 2](milestone-2.md).

**Goal:** a menu-bar app that records, transcribes and writes notes with one click, has a scratchpad for your own bullets, and lists and searches past meetings. Claude Desktop can search those meetings through a local MCP server.

**Done when:** you use it every day for a week instead of the CLI.

## Key decisions

- **The Swift `notes` CLI becomes the sidecar, unchanged in what it does.**
  - Capture, transcription (Whisper + VAD) and notes (`claude -p`) are already proven and tested in Swift, so the app calls them rather than rewriting them.
  - Rust stays thin: tray, windows, job queue, settings, search index and the MCP server. That keeps the Rust learning curve small.
  - Transcription and notes only move into Rust if a Windows port happens (see step 12), because the Swift sidecar is macOS-only.
- **Markdown files stay the source of truth.** The SQLite index is only for search, and can be rebuilt from the files at any time.
- **The sidecar is stopped through stdin, not a signal.**
  - Tauri's sidecar `kill()` sends SIGKILL, which would leave the WAV headers unfinished.
  - The recorder stops cleanly when it reads `stop` on stdin or when stdin closes.
  - If the app crashes, the pipe closes and the recording is still saved properly.
- **No main window and no Dock icon.** The app is the menu-bar icon. The scratchpad and notes windows open from it.
- **Same files and env vars as the CLI.** The app passes its settings to the sidecar through the env vars that already exist: `MINUTELY_NOTES_DIR`, `MINUTELY_USER_NAME` and `MINUTELY_TEMPLATES`. The CLI keeps working side by side.

## Shape of the code

```
app/                          # Tauri 2 + React + TypeScript (Vite)
  src/
    Scratchpad.tsx            # bullets during a meeting
    Notes.tsx                 # list + search + viewer (Notes / Transcript / My bullets)
    Settings.tsx              # settings, and the first-run Setup window and checks
  src-tauri/
    tauri.conf.json           # tray, windows, externalBin: binaries/notes
    Info.plist                # NSMicrophoneUsageDescription, NSAudioCaptureUsageDescription
    binaries/                 # notes-aarch64-apple-darwin, copied from capture/ by a build script
    src/
      main.rs                 # app setup, tray menu, hotkey
      recorder.rs             # sidecar lifecycle and its JSON events
      jobs.rs                 # queue: transcribe, then summarise, one at a time
      settings.rs             # settings.json in Application Support
crates/
  store/                      # shared by the app and the MCP server: meeting files + SQLite FTS5 index
  mcp/                        # minutely-mcp: stdio MCP server, read-only
capture/                      # unchanged location; gains --events / --json (step 2)
```

The app and `minutely-mcp` share `crates/store`, so search behaves the same in both.

## Steps, each with a checkpoint

0. **Toolchain.**
   - Install Rust with `rustup`. Node 24 is already installed. The Xcode command-line tools are enough for Tauri on macOS.
   - Create a free **Apple Development signing certificate** (Apple ID, through Xcode or the developer site).
     - An ad-hoc signed app gets a new identity on every build, so macOS asks for microphone and audio permission again each time.
     - With a stable certificate the permissions stick.
   - Checkpoint: `npm create tauri-app` builds and opens an empty window.
1. **Menu-bar skeleton.**
   - Tray icon with a menu: Start recording, Stop, Open notes, Settings, Quit.
   - Hide the Dock icon (accessory activation policy). Closing a window hides it rather than quitting.
   - Checkpoint: the icon appears in the menu bar, the menu works, and Quit exits.
2. **Sidecar contract and recording from the app.**
   - In the Swift CLI, add `notes record --session <dir> --events`:
     - It prints one JSON object per line: `started`, `silence` (track and seconds), `audio-back`, `stopped` (with durations).
     - It stops on `stop` on stdin or on stdin closing. SIGTERM still works for the CLI.
   - Add `--json` to `transcribe` and `summarise` so they end with one machine-readable result line (paths, seconds, cost, error and whether Copy for Claude helps).
   - Bundle the CLI as Tauri's `externalBin`, and put the usage strings in the app's `Info.plist`.
   - Write down exactly which permission prompts appear and whose name they show. They should say Minutely, not the terminal.
   - Check that `claude -p` still uses your login when started from the app. A GUI app doesn't get your shell's PATH, so this relies on the CLI's fallback locations for `claude` and `whisper-cli`.
   - Checkpoint: Start and Stop from the menu produce a session folder, a transcript and a notes file, just like the CLI.
3. **Job queue, icon states and notifications.**
   - After Stop, run transcribe, then summarise. Jobs queue, so a new recording can start while the last one is still processing.
   - Icon states: idle, recording (red), processing, and a warning state.
   - On success, show the notification "Notes ready: <title>". Clicking it opens the viewer on that meeting.
   - On failure, show "Notes failed, transcript saved". The viewer then offers Copy for Claude.
   - Checkpoint: record two short sessions back to back, and both get notes in order.
4. **Hotkey and silence safety nets.**
   - `Cmd+Shift+R` toggles recording (global shortcut plugin).
   - When no system audio arrives for 30 seconds, the icon shows a warning and a notification says so. This catches "only my mic was recorded".
   - The recording stops on its own after 10 minutes of silence on both tracks. The sidecar watches the mic for this too, not only the call audio.
   - Checkpoint: pause the call audio for 30 seconds and see the warning; let both tracks go silent and see the auto-stop (use a shorter limit while testing).
5. **Scratchpad.**
   - A small window that stays on top, opened from the menu (*Open scratchpad*) while recording; it doesn't open by itself (decided 2026-12-14). Each line you enter becomes a bullet timestamped from the session start, saved to `bullets.md` as you type, so a crash loses nothing.
   - Closing the scratchpad only hides it; the recording keeps going. *Open scratchpad* brings it back. (Decided 2026-12-14.)
   - **Template change:** neither template says yet what `<my_notes>` is for. Add a rule: the user's bullets show what they cared about, so each one should be covered in the notes and expanded from the transcript. The bullets are not evidence on their own.
   - Checkpoint: `eval/04-bullets` passes, and a real recording with bullets gives notes that follow them.
6. **Notes list and viewer.**
   - A notes window, opened from *Open notes* in the menu. It replaces the *Recent notes* submenu (decided 2026-12-14).
   - The list comes from the sessions folder, not the notes folder, so meetings without notes (failed, nothing heard) are there too.
     - Each session is matched to its meeting file through `meeting-file.txt`, or the `session:` line in a file's header (so a file renamed in Finder is still found).
     - The meeting file stays the source of truth for the notes: edits made in an editor show in the viewer.
     - Grouped by day, newest first. Each meeting shows its status: recording, queued, transcribing, writing notes, ready, no notes, nothing heard.
     - The list reloads when a job finishes and when the window gets focus. Watching the folder is step 7.
   - The viewer has three tabs: Notes, Transcript, My bullets.
     - Notes are rendered with `react-markdown` + `remark-gfm`, which don't run HTML in the text.
   - Actions:
     - Copy as Markdown (notes only, ready to paste into Teams). It copies HTML for Teams, which doesn't format pasted Markdown, with the Markdown as plain text for editors.
     - Open in editor (the default app for `.md`).
     - Regenerate with another template. It asks first, because it replaces the notes and any edits to them. It goes through the job queue.
     - Rename, which updates the `# ` title and the file name, and refuses a name that's taken.
     - Delete meeting: moves the session folder and the meeting file to the Trash, so it can be undone. Not while the meeting is recording or queued. (Decided 2026-12-14.) Several at once too: ⌘-click and ⇧-click select meetings as in Finder, and ⌘⌫ deletes the selection.
   - Fallback view: when a meeting has no notes, it shows the transcript, Copy for Claude (the `notes prompt` output) and a box to paste notes back and save them.
   - Sidecar additions: `notes save <session>` writes notes from stdin as the meeting file (`model: pasted`), and `notes templates` lists the templates.
   - The "Notes ready" notification opens the viewer on that meeting; "Notes failed" opens its fallback view.
   - The list and file code lives in the app (`meetings.rs`) for now; step 7 moves it into `crates/store` with the index.
   - Checkpoint: every meeting from the last few days opens, Copy as Markdown pastes cleanly into Teams, pasted notes save as a meeting file, and Rename, Regenerate and Delete update the list and the files.
7. **Search index.**
   - `crates/store`, plain Rust without Tauri, so the MCP server (step 10) shares it:
     - The file side moves there from `meetings.rs`: headers, matching sessions to meeting files, titles, rename, and each meeting's status as its files show it. The app adds the live states (recording, queued, transcribing, writing).
     - A Cargo workspace at the repo root holds `app/src-tauri` and `crates/store` (and `crates/mcp` later), with one `Cargo.lock` and one `target/`.
   - The index: SQLite with FTS5 (`rusqlite` bundled), in WAL mode so the MCP server can read while the app writes.
     - It lives in `~/Library/Application Support/Minutely/index.sqlite`, not the notes folder, which may be synced.
     - One row per session, not per meeting file, so meetings without notes are found by their transcript. Columns: title, notes, bullets, transcript, with the `porter unicode61` tokenizer ("decided" finds "decide").
     - The transcript comes from `transcript.txt`, else from the meeting file.
   - Keeping it current is one function, `reconcile()`: it compares each session's meeting file, transcript and bullets (path, modified time, size) with what was indexed, re-indexes what changed and drops what's gone. A missing database is simply "everything changed", so rebuilding is the same code.
     - It runs at launch, from `meetings::changed()` (after jobs, rename, delete, save), and when files change on disk: the `notify` crate watches the notes folder and the sessions folder, debounced about a second, ignoring `.wav` writes. A change it finds reloads the list, so edits made in an editor show without refocusing the window.
   - Search:
     - What you type becomes a safe FTS5 query: each word quoted, all must match, the last one as a prefix so results come as you type. Punctuation never errors.
     - Ranked by relevance (`bm25`, title > notes > bullets > transcript), each result with its date and a snippet with the matches marked. (Decided 2026-12-14: relevance, not newest first.)
     - No date search: the list is already grouped by day, and step 10's `list_meetings` takes a date range. (Decided 2026-12-14.)
   - In the notes window: a search box above the list (`⌘F` focuses it, Esc clears it). A result opens on the tab where it matched, with the matches highlighted and scrolled to (the CSS Custom Highlight API, which doesn't change the page). Multi-select and delete work on results too.
   - Checkpoint: delete the database, relaunch, and the same searches give the same results. A word added to a note in an editor is found within a couple of seconds.
8. **Settings and first-run setup.**
   - Settings:
     - Notes folder. Notes already written stay where they are and still open (through `meeting-file.txt`, or the `session:` header line if you move them yourself).
     - Your name.
     - Default template and model (sonnet, opus or haiku).
     - Hotkey. The new one is registered before the old one is let go, so a combination another app holds is refused and the old one keeps working. This answers the hotkey question: `⌘⇧R` stays the default.
     - Launch at login, through `SMAppService.mainApp`. macOS keeps it, not `settings.json`, so the toggle shows what System Settings → Login Items shows.
     - Days to keep audio (default 7, 0 keeps it for ever).
   - Stored as `settings.json` in Application Support (`store::Settings`). There are no secrets to store.
     - **The CLI reads it too** (decided 2026-12-14), so the terminal and the app agree on the notes folder, name, template and model. The app passes nothing to the sidecar; env vars still win over the file.
     - `Store::locate()` reads the notes folder from it, so the MCP server (step 10) finds the same folder.
   - Setup checks are `notes check [--json] [--ask-microphone]` in the CLI, which finds everything the way the jobs do. Each check is ok, a problem, not asked yet, or unknown, with a fix-it hint:
     - Microphone permission, with Allow or Open System Settings.
     - System-audio permission. There's no public API, so it uses the private `TCCAccessPreflight`, looked up at run time; without it the check says "checked on your first recording" and the no-call-audio warning covers it (decided 2026-12-14).
     - `whisper-cli` installed.
     - The Whisper and VAD models present, and not a failed download (under 100 KB). The hint is the `curl` command.
     - Claude Code installed and logged in (`claude auth status --json`, no tokens spent). It shows the organisation, never the email.
     - The notes folder can be created and written.
   - First run (no `settings.json`): a Setup window with your name, the notes folder and the checks. Its button writes `settings.json`, so it doesn't come back.
   - Later launches run the checks quietly. A failing one adds "⚠️ Finish setup…" to the tray menu and shows the warning icon; no window pops up (decided 2026-12-14). The Settings window has the checks too, and runs them again whenever it comes forward.
   - In-app model downloads wait for milestone 4.
   - Checkpoint: with a model renamed away, setup flags it with the right hint, and everything passes once it's back.
9. **Audio retention.**
   - On launch and once a day, delete `me.wav` and `others.wav` from sessions older than the setting. Transcripts, notes and JSON files stay.
   - Decided 2026-12-14:
     - A session with no `transcript.txt` keeps its audio whatever its age: the audio is the only copy of that meeting. An empty transcript (nothing heard) doesn't count as missing.
     - Audio is deleted for good, not moved to the Trash, since the point is disk space. (Deleting a meeting still uses the Trash.)
     - Lowering the setting asks first when it would delete anything now ("This deletes the audio of 4 meetings now…"), then deletes straight away.
   - How it's built: `store::retention` (`old_audio`, `prune_audio`). The age is the WAVs' modified time, which is when the recording stopped, so there's no time-zone arithmetic on folder names. The app runs a pass at launch and every hour (a 24-hour sleep stretches while the laptop sleeps), skipping a session that's recording or has a job.
   - Checkpoint: a session backdated past the limit loses its audio and nothing else.
10. **MCP server (`minutely-mcp`).**
    - A stdio server in Rust using `rmcp`, the official Rust MCP SDK. It's read-only and reads `crates/store`.
    - Tools:
      - `list_meetings` (date range).
      - `search_meetings` (query).
      - `get_meeting` (notes, bullets and transcript).
    - Register it in Claude Desktop's config, and in Claude Code with `claude mcp add`.
    - Meeting content only leaves the laptop when you ask Claude something, through the same approved account.
    - Decided 2026-12-15:
      - `get_meeting` gives the notes and bullets, and the transcript only when asked for (`include_transcript`), so reading several meetings doesn't fill Claude's context. A long transcript comes in parts of about 48k characters (`transcript_part`), under the clients' limits on tool output.
      - The server brings the shared search index up to date before each search, so it's right when the app isn't running. That's its only write, and the index is a disposable copy of the files.
      - A search needs every word, as in the app. When nothing has them all, it falls back to any word and says so, since Claude sometimes sends a whole question.
      - Registration is by hand for now (below). A "Connect to Claude" button would edit another app's config; that waits for the milestone 4 installer.
    - How it's built: `crates/mcp` (`minutely-mcp`), on `rmcp` 3. The tools are plain functions in `lib.rs`; `main.rs` wraps them. Results are markdown text, not JSON. `app/scripts/build-sidecar.sh` builds it and the app bundles it as a second `externalBin`, so it's signed with the app and sits at `Minutely.app/Contents/MacOS/minutely-mcp`.
    - Registering it (with the app in `/Applications`; otherwise use the path to your copy):
      - Claude Code: `claude mcp add --scope user minutely -- /Applications/Minutely.app/Contents/MacOS/minutely-mcp`
      - Claude Desktop: add this to `mcpServers` in `~/Library/Application Support/Claude/claude_desktop_config.json`, then quit and reopen Claude:
        ```json
        "minutely": { "command": "/Applications/Minutely.app/Contents/MacOS/minutely-mcp" }
        ```
      - Note-writing isn't affected: the CLI runs `claude -p` with `--tools ""` and `--strict-mcp-config`, so it never sees this server.
    - Checkpoint: in Claude Desktop, "what did we decide about funderswaps?" is answered from your notes, with the meeting it came from.
11. **A week of daily use (the done check).**
    - Use the app for every meeting you record, and keep the CLI only for debugging.
    - Keep a short friction log in [friction-log.md](friction-log.md). It becomes the input for milestone 4.
12. **Second OS (Windows).** Not doing it for now: both testers are on macOS (decided 2026-12-15).
    - Capture through WASAPI loopback plus the mic, as scope.md describes.
    - Transcription and notes would then move from Swift into Rust, so both OSes share them.
    - **Recommendation:** split this out as milestone 3b, and do it only if one of your two testers is on Windows. It's as big as the rest of this milestone, and you can't use it yourself on the Mac.

## Risks to watch

- **Permissions in a bundled app.**
  - macOS asks on behalf of the app, not the sidecar, so the usage strings must be in the app's `Info.plist`.
  - Without a stable signing certificate, macOS asks again after every rebuild.
  - Step 2 checks both early.
- **PATH in GUI apps.** Apps launched from Finder don't see `/opt/homebrew/bin` or `~/.local/bin`. The CLI already looks in those places, and setup shows where it found each tool.
- **WAV headers.** Never stop the recorder with SIGKILL. Stop it through stdin as described above.
- **Rust learning curve.** Keep logic in the proven Swift CLI and in small, separate Rust modules. Reach for Tauri plugins before writing native code.
- **Tray quirks on macOS.** No Dock icon means windows need care to come to the front, and closing must hide rather than quit.
- **Claude Code changes.** Same as milestone 2: the invocation stays in one place in the CLI, and the version is logged.
- **Disk space.** About 58 MB per track for 30 minutes. The retention setting handles it.

## Out of scope for this milestone

- Signing for other people, auto-update and installers. Those are milestone 4.
- In-app model downloads (milestone 4).
- Live transcription, calendar integration and speaker names beyond Me and Others.
- Editing notes inside the app. "Open in editor" covers it.
- MCP tools that write (`save_notes`).
- Windows, unless it's pulled in as milestone 3b.

## Open questions

- [x] Which OS do your two testers use? macOS only for now, so step 12 is skipped and milestone 4 follows step 11 (decided 2026-12-15).
- [x] Hotkey: `Cmd+Shift+R` conflicts with reload in some apps. Keep it, or pick another? Keep it as the default; step 8 makes it a setting (decided 2026-12-14).
- [x] Should closing the scratchpad stop the recording, as scope.md says, or only hide it? Only hide it (decided 2026-12-14).

## Progress

- **Step 0 (toolchain):** Rust installed with `rustup` (minimal profile). The Tauri app is scaffolded in `app/` (React + TypeScript + Vite) and builds.
  - Signing: an Apple Development certificate from Xcode (Settings → Accounts → Manage Certificates). `tauri.conf.json` names it as `"signingIdentity": "Apple Development"`, which `codesign` matches, so no personal name is in the repo.
    - **Gotcha:** the new certificate wasn't a valid identity (`security find-identity -v -p codesigning` showed 0) until Apple's WWDR G3 intermediate was imported from https://www.apple.com/certificateauthority/AppleWWDRCAG3.cer. Only the expired 2023 intermediate was installed.
    - Checked: after a code change and rebuild, Start records with no new permission prompts.
- **Step 1 (menu-bar skeleton):** done.
  - Tray menu: Start recording, Stop, Open notes, Settings…, Quit Minutely. Until step 2 wires the sidecar, Start and Stop only switch the menu items and the icon (a red dot while "recording"); nothing is recorded.
  - Checked by hand: Notes and Settings open, close and reopen.
  - No Dock icon: accessory activation policy, plus `LSUIElement` in `app/src-tauri/Info.plist`, which also holds the microphone and audio-capture usage strings.
  - Notes and Settings are placeholder windows, created on first use and hidden on close. The app keeps running with no windows open; only Quit exits.
  - Run it with `cd app && npm run tauri dev`.
- **Step 2 (sidecar contract and recording from the app):** done.
  - Checkpoint passed with mic-only recordings, without a Teams call:
    - Start and Stop in the dev app produced the session folder, transcript and meeting file, and the file opened.
    - The bundled `Minutely.app`, opened from Finder, did the same.
  - Permission prompts in the bundled app: one for the microphone, then one for system audio ("“Minutely” would like access to record your system audio."). Both name Minutely and show our usage strings. From `tauri dev`, macOS asks on behalf of the terminal instead.
  - **Gotcha:** Tauri signs the bundle with the hardened runtime. Without the `com.apple.security.device.audio-input` entitlement, the microphone is denied silently with no prompt at all. `app/src-tauri/Entitlements.plist` adds it, and Tauri applies it to both the app and the sidecar.
  - `notes record --events [--session dir] [--all]`:
    - Records in the foreground. Without `--session` it makes a new session folder, as `notes start` does.
    - Prints one JSON object per line on stdout:
      - `started` (session, pid, mode, tapped processes).
      - `silence` and `audio-back` with `track`: `others` (step 4) or `me` (the mic stopped delivering audio, added 2026-12-15), `out-of-step` with `track` and `seconds` (a track being saved at the wrong speed, added 2026-12-16), and `auto-stop` (step 4).
      - `stopped` (session, `me_seconds`, `others_seconds`).
      - `error` (message), which ends it with exit 1.
    - Stops on a `stop` line on stdin or when stdin closes. SIGINT/SIGTERM still work.
    - Its log also goes to `recorder.log` in the session folder.
    - SIGPIPE is ignored and all output ignores write errors, so a recorder whose app has quit or crashed still finishes its WAV files. Checked: closing stdin with nobody reading stdout gives a valid WAV and `stoppedAt` in meta.json.
    - It refuses to start while another recorder is running, and removes the session folder it made if it fails before recording.
  - `transcribe --json` and `summarise --json` end with one result line instead of the usual output:
    - `{"ok": true, "transcript": …, "seconds": …, "empty": …}`.
    - `{"ok": true, "file": …, "title": …, "seconds": …, "cost_usd": …}` (`title` added in step 3).
    - `{"ok": false, "error": …}`, plus `fallback_helps` from summarise, with exit 1.
  - The app runs the sidecar with plain `std::process` rather than the shell plugin, which kills children with SIGKILL on exit (`app/src-tauri/src/recorder.rs`).
    - Start runs `notes record --events`. Stop writes `stop` and closes stdin.
    - After `stopped`, the session goes to the job queue (step 3).
    - Quit while recording stops the recorder and waits up to 15 seconds for it. That session is kept but not transcribed.
  - `npm run sidecar` (`app/scripts/build-sidecar.sh`) builds the CLI in release and copies it to `src-tauri/binaries/notes-<triple>`. The `tauri dev` and `tauri build` commands run it first. `binaries/` is gitignored.
  - Templates are bundled into `Minutely.app/Contents/Resources/templates`, and the CLI now looks there too.
  - `claude` is a native binary in `~/.local/bin` and `whisper-cli` is in `/opt/homebrew/bin`. Both are in the CLI's fallback locations, so the GUI app's short PATH doesn't matter.
  - Build the app with `cd app && npm run tauri build`. It ends up at `target/release/bundle/macos/Minutely.app` (at the repo root since step 7 made it a Cargo workspace).
- **Step 3 (job queue, icon states and notifications):** done.
  - Checkpoint passed in the bundled app:
    - Two short recordings back to back were queued at the same time ("2 pending") and processed in the order they were recorded.
    - A recording can start while an earlier one is still being transcribed or summarised.
  - The failure path was checked by launching with a stand-in for `claude` that waits and then fails: `open --env MINUTELY_CLAUDE=<script> Minutely.app`.
  - `app/src-tauri/src/jobs.rs`: one worker thread takes sessions from a channel and runs `transcribe --json` and then `summarise --json` on each.
  - Icon states, in priority order (the icons are drawn by `app/scripts/draw-icons.swift`):
    - Recording: the waveform in red.
    - A failure not looked at yet: a grey waveform with an amber triangle (`tray-warning.png`).
    - Notes being written: the waveform with three dots (`tray-processing.png`, a template icon).
    - Otherwise idle: the waveform (`tray.png`, a template icon).
    - The tooltip shows how many meetings are queued.
  - Notifications (`app/src-tauri/src/notify.rs`) use UNUserNotificationCenter through `objc2-user-notifications`, rather than the notification plugin, which can't handle clicks on macOS.
    - Each notification's identifier says what a click does.
    - They're silent, because they often arrive during the next meeting.
    - "Notes ready: <title>": a click opens the meeting file. Step 6 opens the notes window on the meeting instead.
    - "Notes failed, transcript saved" or "Transcription failed": a click shows the full error. When the transcript is there, it also offers **Copy for Claude** (`notes prompt` piped to `pbcopy`).
    - A failure also adds "⚠️ Notes failed…" at the top of the tray menu. The warning stays until every failure has been looked at.
    - They need a bundle identifier, so in `tauri dev` the app falls back to opening the file or showing a dialog.
    - **Gotcha:** macOS asks for notification permission with a banner. Missing or closing it counts as "no". Turn notifications on in System Settings → Notifications → Minutely, and choose Persistent if you don't want to miss them. Missed ones stay in Notification Center.
  - "Recent notes" submenu (`recent.rs`, removed in step 6):
    - The 5 newest meeting files in the notes folder, plus "Show all in Finder", so a missed notification doesn't lose the meeting.
    - It takes the place of "Open notes" until step 6's notes window exists.
  - Quit while notes are still being written asks first. Queued sessions keep their recordings but get no notes.
- **Step 4 (hotkey and silence safety nets):** done.
  - Checked in the bundled app, launched with `open --env MINUTELY_AUTO_STOP_SECONDS=60`:
    - `⌘⇧R` starts and stops recording from another app.
    - With nothing from the call, the warning icon and the "No call audio" notification came after about 30 seconds.
    - The recording stopped itself after a minute of quiet and went to the job queue.
    - Not checked yet: the warning clearing when call audio comes back. Check it in a real call.
  - Hotkey: `CmdOrCtrl+Shift+R` through `tauri-plugin-global-shortcut`, registered from Rust. The menu shows it next to Start and Stop. If another app already holds it, the app logs that and the menu still works. It takes hard-reload away from browsers and VS Code while Minutely runs (see the open question); step 8 makes it a setting.
  - The sidecar measures each buffer's RMS level:
    - Call audio counts as sound at any level, because it is digital silence when nothing plays.
    - The mic counts as sound above -40 dBFS. A quiet room measured about -58 dBFS per second and typing up to about -36, while speech into a laptop mic is around -30 to -20. Loud typing can therefore keep a recording going.
    - Once a minute, `recorder.log` records the loudest level on each track, for tuning the threshold after real calls.
  - No call audio for 30 seconds: the sidecar sends `silence`.
    - The tray shows the red waveform with an amber triangle (`tray-recording-warning.png`), and the tooltip says "recording, but no call audio".
    - The notification "No call audio" appears. A click explains what to check: the others may just be quiet, the call must play through this Mac, and the System Audio Recording permission.
    - On `audio-back`, or when recording stops, the icon goes back to normal and the notification is removed.
    - In `tauri dev` there is no fallback dialog, because a dialog in the middle of a call would be worse than the icon alone.
  - Both tracks quiet for 10 minutes: the sidecar sends `auto-stop` and stops itself as if Stop had been chosen, then the notification "Recording stopped" appears.
    - `MINUTELY_AUTO_STOP_SECONDS` shortens the limit for testing, and `0` turns it off.
    - The CLI auto-stops too, and keeps its recorder info so that `notes stop` still transcribes the session.
- **Step 5 (scratchpad):** done.
  - Checked in the bundled app: opened from the menu while recording, notes typed, edited, the window closed and reopened with them still there, and the notes followed the bullets.
  - The window opens only from *Open scratchpad* in the menu (enabled while recording), never by itself. It stays on top, sits top right of the main screen, and is on every Space. Closing it hides it; it hides itself when the recording stops.
  - Each note is stamped `[hh:mm:ss]` from the recording start, like the transcript, at the moment you start typing it. Entered notes can be edited, and an emptied one goes away.
  - The page sends the whole list (including a note not yet entered) on every change. `save_bullets` writes `bullets.md` through a temporary file and rename, and only for the session still recording; the page knows it by folder name, never a path.
  - Prompt: the shared rules (not each template) now say what the notes are: shorthand showing what mattered, each to be covered and expanded from the talk around its time, not built on where the transcript doesn't back them, and their times never copied into the notes.
  - `eval/04-bullets` now has timestamped bullets and passes: every bullet covered, timestamps taken from transcript lines.
  - Not checked yet: the window over a full-screen Teams call.
- **Step 6 (notes list and viewer):** done.
  - Looked over in the bundled app on 2026-12-14. Not confirmed yet: Copy as Markdown pasted into Teams.
  - `app/src-tauri/src/meetings.rs` lists the session folders and matches each to its meeting file (`meeting-file.txt`, else the `session:` line of the file headers). Nothing is cached; every load reads the files.
  - A meeting's status comes from the recorder, the job queue (which now records each session's stage: queued, transcribing, writing) and the files.
  - Jobs are now `Recorded` (transcribe, then summarise) or `Regenerate` (summarise with a template). A newer outcome replaces an older failure of the same meeting.
  - Failures stay listed until the notes are written; the tray warning only lasts until the meeting is opened in the notes window. The failure dialog is gone: the fallback view shows the error.
  - Rename rewrites the first `# ` line after the header and renames the file with the CLI's file-name rules, keeping the date and time. A case-only rename works.
  - Delete uses NSFileManager's `trashItemAtURL` (no Finder sound, Put Back works), for one meeting or a ⌘/⇧-click selection.
  - Copy as Markdown writes `text/html` (the rendered notes) and `text/plain` (the Markdown) through the browser clipboard API.
  - Confirmations use the dialog plugin's `ask` (`dialog:allow-ask`).
- **Step 7 (search index):** done; looked over in the notes window on 2026-12-14.
  - Checked in the bundled app on 2026-12-14:
    - At launch, every session folder got a row in the index.
    - A session folder added and then removed on disk was indexed and dropped within about 2 seconds, with the app untouched.
    - Checkpoint: the database was deleted and the app relaunched, and a search gave the same meetings in the same order.
  - `crates/store` (no Tauri):
    - `Store` holds the file side moved from `meetings.rs`, and the transcript now falls back to the one in the meeting file.
    - `Index` is the FTS5 index, with `reconcile()` and `search()`. Its unit tests cover the search parts, edits, renames, deletes, a rebuild, a damaged database and awkward queries.
  - The notes' `# ` title is left out of the notes column, so a title match shows as a title match, not a notes snippet.
  - A database it can't use is deleted and made again. So is one with an older schema (`user_version`).
  - The repo root is now a Cargo workspace, so the app builds to `target/release/bundle/macos/Minutely.app` at the root. The old `app/src-tauri/target/` can be deleted.
  - The watcher (`notify-debouncer-mini`) ignores `.wav` and `.log` changes. A missed-events rescan reconciles everything.
  - Highlighting in the viewer stems roughly ("decided" → "decid"), so most matches the index finds by stem are marked too.
- **Step 8 (settings and first-run setup):** built; not yet looked over in the Settings and Setup windows.
  - Checked on 2026-12-14:
    - Checkpoint, with the bundled sidecar: with `ggml-large-v3-turbo.bin` renamed away, `notes check` flagged the Whisper model as missing with the download command and exited 1. With it back, every check passed.
    - The bundled app, launched with no `settings.json`, opened the Setup window.
    - With a `settings.json` in a throwaway home folder, the CLI wrote to its notes folder, used its name and its template.
  - `store::Settings` (camelCase JSON, every field optional) has tests for missing, partial and broken files, and for blanks being saved as the default.
  - `save_settings` checks the model and template, swaps the hotkey (and the menu's shortcut text), writes the file through a temporary file and rename, and, if the notes folder changed, watches the new one and re-indexes.
  - Launch at login is only offered in the built app: a development build isn't an app bundle.
  - Not checked yet: launch at login, a hotkey change, a notes-folder change, and Allow for the microphone on a Mac that hasn't been asked.
- **Step 9 (audio retention):** built; not yet looked over in the Settings window.
  - Checkpoint, on 2026-12-14 with the bundled app: two fake sessions (blank WAVs backdated to 1 November, no real meeting), one with a transcript and one without. At launch the first lost its WAVs and kept `meta.json` and the transcript; the second kept its audio; today's real sessions were untouched. The fake sessions were then removed.
  - Not checked yet: the "Delete old audio?" question when lowering the setting.
  - `store::retention` has tests: old audio goes and nothing else does; recent audio, a 0-day setting, a session with no transcript and a busy session are left alone; one track alone is enough.
- **Step 10 (MCP server):** done.
  - `crates/mcp` has tests: date ranges and bad dates; search snippets, the any-word fallback and meetings added while the app isn't running; notes without the transcript by default; a long transcript in parts with nothing lost or doubled; unknown and unsafe ids (`../..`) refused. `tests/stdio.rs` starts the binary against a made-up home folder and talks MCP to it: start-up, the tool list and a call to each tool.
  - Checked: the bundled, signed `minutely-mcp` lists the real meetings.
  - Checkpoint passed on 2026-12-15, with the app copied to `/Applications` and the server added to Claude Desktop's config by hand. Claude Desktop loaded the three tools. It answered from the notes, naming the meeting, for a question by date, a search question (the funderswap one), and a follow-up that needed the transcript.
  - Not done: registering it in Claude Code.
- **Mic dropout found in the first real meeting (2026-12-15):** fixed; not yet checked in a real call.
  - What happened: the Me track stopped 13 seconds into a 3-minute Teams call, so the transcript had no Me lines at all. AVAudioEngine stops when the input device's setup changes, which Teams does when it turns on voice processing to join a call, and `MicCapture` never restarted it. Separately, some of the user's own voice was on the Others track; not yet explained (far-end echo is the likeliest guess).
  - Reproduced without sound: while `notes record` ran, a second process turned on voice processing on the input. The old recorder's `me.wav` stopped at 6 of 25 seconds; the fixed one restarted the mic and kept the full 25.
  - Fixes:
    - `MicCapture` restarts on `AVAudioEngineConfigurationChange`, with a fresh engine.
    - A watchdog in the recorder restarts the mic if no buffers come for 5 seconds (at most every 15), in case the notification never comes.
    - `TrackWriter` writes silence over any break of 0.25 s or more, so the tracks stay lined up after a restart. `meta.json` records `gaps` and `gapSeconds` for each track.
    - The mic keeps only its first channel: under voice processing the input briefly had 3 channels, and the extra ones can carry what the speakers play.
    - After 15 seconds with no mic audio, the recorder sends `silence` for `me`; the app shows "Your mic isn't being recorded" and the warning tray icon.
  - Still to check: a real Teams call where recording starts before joining, and switching to a headset mid-call.
- **Call audio squashed through a headset at 8 kHz (2026-12-16):** fixed; not yet checked in a real call.
  - What happened: in a 29-minute Teams call the Others track was saved as 4.9 minutes, six times too fast, so whisper heard no speech in it. The USB headset was the output device and ran at 8 kHz. The process tap always claims 48 kHz, but its buffers come at the aggregate device's rate, which is the output device's, and `SystemTap` believed the tap.
  - Reproduced without sound, with the headset at 8 kHz and a process playing digital silence: 15 seconds came out as 2.5 with the old code and 14.9 with the fix.
  - Fixes:
    - `SystemTap` labels the buffers with the aggregate device's sample rate, and follows it when it changes mid-recording.
    - Every 5 seconds the recorder compares each track's length with the clock. At 5 seconds out, it logs a warning and sends `out-of-step` once per track; the app shows "This recording may not be usable".
  - A recording squashed this way can be rescued by slowing the WAV down, with lower quality. Whisper then got stuck repeating one sentence for five minutes of it; `-mc 0` (no carried-over context) avoided that. `notes transcribe` doesn't use it.
  - Still to check: a real call through the headset, and the new notification in the built app.
