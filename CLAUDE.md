# Minutely

A bot-free meeting notes app. It records your own mic and the other side of the call locally, transcribes them with whisper.cpp, and gets notes written by Claude through Claude Code.

## Where things stand

- Milestone 1 (capture CLI) and milestone 2 (notes via `claude -p`) are built. Both still need real-call testing: see the Progress sections in their docs.
- Milestone 3 (Tauri tray app) is under way: steps 0–10 are built (the app records, with a `⌘⇧R` hotkey, a no-call-audio warning, auto-stop after 10 minutes of silence and a scratchpad for your own bullets, and a notes window that lists, searches, views, renames, regenerates and deletes meetings; it queues sessions for transcription and notes through the `notes` sidecar and notifies when they're ready; a Settings window and first-run setup checks; old audio is deleted after the "keep audio" days, unless a meeting has no transcript). Step 10, the `minutely-mcp` server for Claude, works in Claude Desktop. Step 11, a week of daily use, runs alongside milestone 4. See [docs/milestone-3.md](docs/milestone-3.md).
- Milestone 4 (team beta for two macOS testers: bundled whisper, in-app model download, Connect to Claude, a dmg from a release script, no Developer ID or notarization, which is out of scope for good) is under way: steps 1 (bundled whisper-cli), 2 (model download in Setup and Settings, `notes models --download`) 3 (Connect to Claude in Settings, `connect.rs`) and 4 (beta polish: no transcript in the logs, `~/Library/Logs/Minutely/app.log`, Collect logs in Settings, Launch at login in Setup) are done. Step 5 (`scripts/release.sh`, and a clean-install test) is done, and step 6, the tester guide ([docs/beta-guide.md](docs/beta-guide.md)), is written; next is step 7, handing 1.0.0 to the testers. See [docs/milestone-4.md](docs/milestone-4.md).
- Milestone 5 (calendar: event titles and attendees through Claude's Microsoft 365 connector, names in the notes, a prompt to record when you join a Teams call, and an opt-in "Start automatically") is complete as built (2026-12-16): `notes calendar`, each recording's `event.json` with Change in the scratchpad, the event in the notes, list, viewer, search and `minutely-mcp`, renames in `title.txt`, and `notes watch` with the prompt, the Meetings submenu and Start automatically in `calls.rs`. It hasn't been tested in use yet: a day of calls in the built app (steps 2, 4 and 5's checkpoints), the testers' connectors and a week of use are carried into testing, along with a release for the testers. See [docs/milestone-5.md](docs/milestone-5.md).
- Milestone 6 (who said what: diarization of `others.wav` with FluidAudio, names from Teams' speaking highlight read through Accessibility, then Claude's clues and a who's-who panel; no voiceprints) is planned (2026-12-16). Step 6 (the notes prompt reading names and `Speaker N` labels, and eval cases 09–12) is built, and step 0, the spikes, is done but for two Teams layouts. Steps 1 (the speaker separation model in the download) and 2 (`Speaker N` in the transcript, `speakers.json`) are built, and the notes name an unnamed voice only on strong clues. Step 3 (`teams.jsonl`, whose Teams tile is lit up) and step 4 (Teams' names on the voices, `VoiceNames.swift`) are built and tried on two test calls with one guest; real group calls are still to come, and settle step 4's limits. Step 5 (names from what was said, `VoiceClues.swift`, run before the notes) is built and passes its made-up calls. Step 7 is next. See [docs/milestone-6.md](docs/milestone-6.md).
- Only read the doc for the milestone you're working on. [docs/scope.md](docs/scope.md) is the full MVP scope; open it only when a scope question comes up.

## Layout

- `capture/`: the Swift `notes` CLI (`start`, `stop`, `transcribe`, `diarize`, `names`, `clues`, `summarise`, `prompt`, `save`, `templates`, `check`, `models`, `calendar`, `watch`, `tiles`; `record --events` and `--json` for the app). Build with `cd capture && swift build`; `swift test` runs its tests (`capture/Tests/`).
- `app/`: the Tauri 2 tray app (React + TypeScript). Run with `cd app && npm run tauri dev`; `npm run tauri build` makes `target/release/bundle/macos/Minutely.app` (the repo root is a Cargo workspace). Both build three sidecars into the app first: the CLI, `minutely-mcp` and a static `whisper-cli` from a pinned whisper.cpp release (`app/scripts/build-whisper.sh`, needs `brew install cmake`; its source goes in `app/build/`). The icons are drawn by `swift app/scripts/draw-icons.swift <out-dir>`: copy the `tray*.png` into `app/src-tauri/icons/` and run `npm run tauri icon <out-dir>/icon-1024.png` (then delete the `android/`, `ios/` and `64x64.png` it adds).
- `scripts/`: `set-version.sh <x.y.z>` sets the version everywhere; `release.sh` builds, checks and tags a release dmg from a clean tree (`target/releases/Minutely-<version>.dmg`).
- `crates/store`: settings, meeting files, audio retention and the SQLite FTS5 search index, shared by the app and the MCP server. `cargo test --workspace` runs its tests.
- `crates/mcp`: `minutely-mcp`, a read-only stdio MCP server (`list_meetings`, `search_meetings`, `get_meeting`) for Claude Desktop and Claude Code. The app bundles it; how to register it is in docs/milestone-3.md, step 10.
- `templates/`: note templates (`default.md` is the topics layout, `brief.md` the older one).
- `eval/`: synthetic transcripts and a checklist. `eval/run.sh [model] [template]` runs them all. `eval/clues.sh [runs] [model]` checks who step 5 names in the calls in `eval/clues/`.

## Runtime facts

- Sessions: `~/Library/Application Support/Minutely/sessions/<yyyy-MM-dd_HHmmss>/` (`me.wav`, `others.wav`, `transcript.txt`, `speakers.json`, who spoke when on the other side, their names and the lines that gave them, `teams.jsonl`, whose Teams tile was lit up, `bullets.md`, `event.json`, the calendar meeting, when the calendar is on or after Sync with calendar, and `title.txt` once renamed in the app, which then beats the event's title). The app deletes the WAVs once they're older than the "keep audio" setting (default 7 days) and the session has a transcript.
- Models (not in the repo, on purpose): `~/Library/Application Support/Minutely/models/` holds `ggml-large-v3-turbo.bin` the Silero VAD model `ggml-silero-v5.1.2.bin` and, optionally, the `speaker-diarization/` folder (who spoke when). Their URLs, sizes and SHA-256 are pinned in `capture/Sources/notes/Models.swift`; `notes models --download` (or Download in the app) fetches them.
- Notes are written to `~/Documents/Meeting Notes/` unless the notes folder setting says otherwise.
- Settings: `~/Library/Application Support/Minutely/settings.json`, written by the app and read by the CLI too (env vars win over it).
- Search index: `~/Library/Application Support/Minutely/index.sqlite`. It's safe to delete; the app rebuilds it from the files.
- Env overrides: `MINUTELY_MODEL`, `MINUTELY_VAD_MODEL`, `MINUTELY_NOTES_DIR`, `MINUTELY_USER_NAME`, `MINUTELY_TEMPLATES`, `MINUTELY_CLAUDE`, `MINUTELY_CLAUDE_TIMEOUT`, `MINUTELY_CALENDAR_TIMEOUT` (default 60), `MINUTELY_DIARIZE` (0 turns off telling voices apart), `MINUTELY_TEAMS_NAMES` (0 turns off reading Teams' tiles), `MINUTELY_CLUES` (0 turns off names from what was said), `MINUTELY_AUTO_STOP_SECONDS` (default 600, 0 turns it off).

## Rules

- No API keys anywhere. Claude is only reached through Claude Code (`claude -p`) on the company-approved account. The app never handles a claude.ai login.
- Data stays on the laptop. Audio never leaves it; only transcripts go to Claude.
- Never commit real meeting transcripts or notes. Docs may describe findings but must not quote real meetings.
- Ask before playing any sound through the speakers (`afplay`, `say`, etc.).
- Ask before pushing.
