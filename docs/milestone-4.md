# Milestone 4: Team beta

Plan for milestone 4 of [scope.md](scope.md). It builds on the tray app from [milestone 3](milestone-3.md).

**Goal:** your two colleagues install Minutely from a dmg and record a real meeting. They need nothing beyond Claude Code and no help from you.

**Done when:** both testers get notes from a real Teams call. Their only setup is installing the app, approving it once, granting permissions, downloading the models in the app and having Claude Code signed in.

This is smaller than scope.md's milestone 4 (decided 2026-12-15):
- No Developer ID signing or notarization for now.
- No CI, no auto-update and no Windows.

Two testers on macOS don't need those yet. They're listed under "Later" below.

## Key decisions (2026-12-15)

- **The beta is signed with the Apple Development certificate only.**
  - It isn't notarized, so the first time a tester opens it, macOS blocks it.
  - Each tester approves it once: Open Minutely, then System Settings → Privacy & Security → Open Anyway. On macOS 15 and later, right-click → Open no longer gets past this.
  - The certificate stays the same between releases, so the microphone and system-audio permissions survive updates.
  - A Developer ID certificate needs a paid Apple Developer account, and only its account holder can create one. If that comes, signing and notarizing are a change to the release script, not to the app.
- **Whisper is bundled.**
  - whisper.cpp is built from a pinned release as a third sidecar, `whisper-cli`. It's statically linked, with Metal and its shaders compiled into the binary, and it's signed with the app.
  - Testers don't need Homebrew.
  - The CLI checks for the bundled copy next to itself first, then falls back to PATH and Homebrew as now. Running `swift build` and the CLI in a terminal still works.
- **Models are downloaded in the app.** The dmg holds the app and nothing else.
  - The Whisper model (1.6 GB) and the VAD model come from Hugging Face over HTTPS, at pinned URLs, and are checked against pinned SHA-256 hashes.
- **Releases come from a script on your Mac.** It builds, checks the signatures and makes `Minutely-<version>.dmg`.
  - You send the dmg over Teams or OneDrive.
  - To update, a tester quits Minutely, drags the new copy into Applications, replaces the old one and opens it again. There's no auto-update.

## Steps, each with a checkpoint

1. **Bundle whisper-cli.**
   - `app/scripts/build-whisper.sh` builds a pinned whisper.cpp tag with CMake:
     - Flags: `BUILD_SHARED_LIBS=OFF`, `GGML_METAL=ON`, `GGML_METAL_EMBED_LIBRARY=ON`, `WHISPER_BUILD_EXAMPLES=ON`, `WHISPER_BUILD_TESTS=OFF`.
     - It copies `whisper-cli` to `src-tauri/binaries/whisper-cli-<triple>`, and skips the build when that copy is already there for the pinned tag.
     - CMake becomes a build-time requirement (`brew install cmake`); testers don't need it.
   - The source goes in `app/build/` (ignored by git), not vendored.
   - Add it to `externalBin` and to `npm run sidecar`.
   - `Transcriber.findWhisperCLI()` looks next to the `notes` executable first. `notes check` shows which copy it found (bundled or Homebrew).
   - Checkpoint:
     - `otool -L` shows only system libraries.
     - With `/opt/homebrew/bin/whisper-cli` renamed away, the app still transcribes, at about the same speed as the Homebrew build.
2. **Model download in the app.**
   - New CLI command `notes models [--download] [--events]`. It lives next to `check`, which already knows the paths and the URLs.
     - It downloads with `URLSession` to `<name>.part`, then checks the SHA-256 and renames the file into place. A file that fails the check is deleted.
     - With `--events` it prints JSON lines: `progress` (bytes, total), `done` and `error`.
     - Interrupting it leaves only a `.part` file, and the next run starts again. Resuming a partial download can come later if downloads drop in practice.
   - In the Setup and Settings windows, a missing model shows a **Download** button. While it downloads, a progress bar shows MB done out of the total, and a Cancel button stops it. When it's done, the checks run again.
   - Pin the two URLs and hashes in one place: `Check.swift` today, which has the URLs.
   - Checkpoint:
     - With the models folder moved away, setup downloads both models and the next recording transcribes.
     - Cancelling halfway leaves no file that looks like a model.
3. **Connect to Claude.**
   - A "Claude" section in Settings with a row each for Claude Desktop and Claude Code. Each row shows "Connected", "Connected to another copy" (with the path and an **Update** button) or "Not connected" (with an **Add** button). The Claude Code row is hidden when Claude Code isn't installed. Nothing is edited until the user clicks.
   - The path registered is the running app's own `minutely-mcp`, next to its executable. It refuses, with "Move Minutely to Applications first", when the app runs from the dmg (`/Volumes/…`) or from a translocated copy (a quarantined app opened from Downloads runs from a random read-only path that changes after a restart). A development build shows its path but can't connect.
   - **Claude Desktop** (`claude_desktop_config.json`, which also holds Claude's preferences and other servers):
     - If Claude Desktop isn't installed, it says so. If the file is missing, it's created with just the `minutely` entry.
     - If the file isn't valid JSON, or `mcpServers` isn't an object, it changes nothing.
     - Before writing, it copies the file to `claude_desktop_config.json.minutely-backup-<unix time>` next to it.
     - It keeps the key order and two-space indent, writes a temporary file and renames it into place, and keeps the file's permissions.
     - An existing `minutely` entry only gets its `command` changed. If that's already the path, the file isn't touched.
     - Then it says to quit and reopen Claude. To test: whether Claude Desktop, if it's open, overwrites the change when it quits.
   - **Claude Code**: the status is read from `mcpServers.minutely` in `~/.claude.json` (instant; `claude mcp get` takes a second). Add runs `claude mcp add --scope user minutely -- <path>`; Update runs `claude mcp remove --scope user minutely` first. `claude` is found the same way the CLI finds it (`MINUTELY_CLAUDE`, PATH, then `~/.local/bin`, `~/.claude/local` and Homebrew).
   - No Disconnect button for now.
   - Unit tests cover the config merge: missing file, invalid JSON, no `mcpServers`, the same path (unchanged), another path, and other servers and preferences kept.
   - Checkpoint: on a Mac without the entry, one click and a restart of Claude Desktop give the three tools. Clicking again changes nothing.
4. **Beta polish.**
   - Fix what the step 11 friction log found that a new user would hit, and mark each one fixed in the log.
   - **No transcript in the logs.** Each session's `whisper.log` held every transcribed line, because whisper-cli prints its results and the CLI saved its stdout there. The CLI now sends only whisper-cli's stderr to the log; the results are already in `me.json` and `others.json`. The app's own log lines name a meeting by its session folder, never by its title.
   - **The app's log:** `~/Library/Logs/Minutely/app.log`. Everything the app writes to stderr (its own lines, the recorder's, the `notes` sidecar's) goes there with a timestamp, when stderr isn't a terminal (in `tauri dev` it stays in the terminal). At startup a log over 1 MB is renamed to `app.log.1`.
   - **Diagnostics:** "Collect logs" in Settings (the plan said "Reveal logs", but the logs sat next to the transcripts) makes `~/Library/Logs/Minutely/minutely-logs-<date>/` and shows it in Finder. It holds:
     - `app.log` (and `app.log.1`), and `checks.json` from `notes check --json`.
     - For the 5 latest sessions, in a folder named after the session: `recorder.log`, `meta.json`, `whisper.log` with any transcript lines (`[hh:mm:ss.mmm --> …]`) dropped, for sessions recorded before the fix, and `claude.json` without the notes (`output` keeps only its error and timing fields, and `result` only when it's an error).
     - Never the audio, transcript, `me.json`/`others.json`, bullets, `prompt.txt`, `notes.md` or the meeting file. A unit test checks a sample session's transcript and bullet text don't reach the collected folder.
     - The tester guide (step 6) says that folder is safe to send. It does hold the Mac's username in paths, the mic's device name and the names of the apps that were tapped.
   - Launch at login in first-run setup: a checkbox, ticked by default, applied when you click Start or Finish later. It's hidden in a development build, and Setup says so when macOS wants it approved in System Settings.
   - The Claude Code row in Settings says "Start a new Claude Code session to use it; sessions already open don't see it."
   - Checkpoint:
     - A new recording's `whisper.log` holds no transcript lines, and the collected folder holds no meeting text.
     - After a first run, Launch at login is on.
     - A first run on a clean user account (step 5) needs no explanation beyond the tester guide.
5. **Release script and a clean-Mac test.**
   - `scripts/release.sh`:
     - Refuses to run with a dirty tree.
     - Reads the version from `tauri.conf.json` and checks that `app/package.json` and `app/src-tauri/Cargo.toml` match it.
     - Runs `npm run tauri build` with the `dmg` target.
     - Checks every binary in the bundle with `codesign --verify --deep --strict` and checks that all of them have the same Team ID.
     - Prints the dmg's path, size and SHA-256.
     - Tags the commit `v<version>` locally. Pushing the tag is a separate, manual step.
   - `scripts/set-version.sh <x.y.z>` sets the version in every file that holds it.
   - Test builds are 0.1.x (0.1.1, then 0.1.2 for the update test). 1.0.0, the first stable version, is kept for step 7.
   - Clean-Mac test, on a new macOS user account on your Mac (empty Application Support, no shell PATH):
     - Get the dmg through Teams or a browser download, so it carries the quarantine flag the way the testers' copies will.
     - Install it and approve it with Open Anyway. Download the models and grant both permissions. Record a test call and connect Claude Desktop.
     - Write down every prompt and its exact wording for the tester guide.
   - Checkpoint:
     - On that account, a meeting goes from recording to notes.
     - `minutely-mcp` runs from Claude Desktop with no Gatekeeper prompt of its own.
     - Installing the next version over it keeps the permissions.
6. **Tester guide.**
   - `docs/beta-guide.md`, written for the testers:
     - What it does and what leaves the laptop (transcripts go to Claude through their own Claude Code; audio never leaves).
     - Install, Open Anyway, permissions, models and Claude Code.
     - Telling people on the call that you're recording.
     - How to send feedback and logs.
     - How to update.
   - No note to IT: the beta is only shared with a coworker (decided 2026-12-15). If their Mac blocks the app, raise it with IT then.
   - Checkpoint: the guide covers every prompt from step 5.
7. **Hand it over (the done check).**
   - Release `1.0.0` and send it to both testers with the guide.
   - They keep their own notes on what gets in the way. You add those to the friction log, described in general terms without quoting their meetings.
   - Done when both have notes from a real Teams call without asking you for help, or every point where they got stuck is fixed.

## Risks to watch

- **Gatekeeper and EDR.**
  - The beta isn't notarized, so the testers' Macs may refuse it outright, if company policy turns off Open Anyway or EDR quarantines it.
  - IT isn't told up front (decided 2026-12-15). If a tester's Mac blocks it, ask IT then; if it stays blocked, that's the case for a Developer ID account.
- **Sidecars under quarantine.** Once a tester approves the app, its nested binaries should run, `minutely-mcp` included, when Claude Desktop starts it. Step 5 checks this with a quarantined copy, not a local build.
- **The certificate's owner and expiry.**
  - The Apple Development certificate belongs to your Apple ID and expires after a year. Releases signed with a new one count as a new app, so testers grant the permissions again.
  - The Team ID is already in the app's code signature; nothing personal goes in the repo.
- **whisper.cpp build drift.** Pin the tag and record it in the release notes. Compare speed and output on an eval transcript against the Homebrew build before switching.
- **Download size.** 1.6 GB over company Wi-Fi or a VPN can be slow or blocked. The download must report a failure clearly and allow starting again. If Hugging Face is blocked on the company network, host the models somewhere internal.
- **The testers' Claude Code.** Notes need Claude Code installed and signed in with their own seat. Setup checks this already. Copy for Claude covers anyone without it.
- **Apple silicon only.** The sidecars are built for `aarch64-apple-darwin`. An Intel Mac needs a universal build.

## Out of scope for this milestone

- Developer ID signing, notarization and stapling.
- CI builds (GitHub Actions) and auto-update. The repo is private, so the updater would need hosting.
- Windows.
- Resuming partial model downloads.

## Later

- With a paid Apple Developer account: sign with Developer ID, notarize with `notarytool` and staple the dmg. These go in `release.sh`.
- CI on tags and auto-update through Tauri's updater, once there are more testers than you can message.

## Open questions

- [x] Are both testers on Apple silicon Macs? Yes (2026-12-15), so the arm64 build is enough.
- [x] Is huggingface.co reachable on the company network and VPN? Yes: the models downloaded there (2026-12-15).

## Progress

- Planned 2026-12-15. Step 11 of milestone 3 (a week of daily use) runs alongside, on real meetings.
- Step 1 done 2026-12-15:
  - whisper.cpp v1.9.6 is pinned, the same version Homebrew has, and its tarball is checked against a pinned SHA-256. The build adds `GGML_NATIVE=OFF`, so it runs on any Apple silicon Mac and not just the one it was built on, and `GGML_BLAS=ON` (Accelerate).
  - The bundled `whisper-cli` is 7.8 MB, links only system frameworks, uses Metal, and is signed with the same Team ID as the other three binaries.
  - On a 3-minute recording it gave the same segments as the Homebrew build in the same time (about 2.5 s). Its first run took 6.5 s, which looks like a one-time Metal shader compile.
  - With Homebrew's `whisper-cli` moved away and an empty PATH, the built app's `notes` reports "Bundled with Minutely" and transcribes a copied session to the same transcript as before.
- Step 2 built 2026-12-15. The app checkpoint (Setup and Settings) is still to do:
  - `notes models [--download] [--events]`. The two models are pinned in `Models.swift`: a URL at a fixed Hugging Face commit (not `main`), the size and the SHA-256. The hashes match Hugging Face's own (`X-Linked-Etag`) and the copies already on this Mac.
  - The download streams to `<name>.part` and hashes as it goes, so there's no second pass over 1.6 GB. It's renamed into place only if the size and hash match. Before starting it checks there's room for the models plus 500 MB.
  - With `--events`, closing stdin cancels. That's the app's Cancel, and it also fires if the app quits. Ctrl-C and SIGTERM cancel too. Each deletes the `.part` file.
  - `notes check` marks a model that's missing or the wrong size with a `download-models` action and its size. The app shows one Download button for whatever is missing, a progress bar with Cancel, and runs the checks again when the download is done. A model set by `MINUTELY_MODEL` or `MINUTELY_VAD_MODEL` is never downloaded over.
  - Tested from the command line:
    - The voice detection model downloads, and the result matches the pinned hash. The bundled, signed `notes` with an empty environment does the same.
    - Cancelling the Whisper model at 47 MB, by closing stdin or with Ctrl-C, leaves only the real models.
    - A wrong pinned hash deletes the file and reports it.
    - Hugging Face gave about 8 MB/s here, so the Whisper model takes 3 to 4 minutes.
  - Recording without the models: it still records, since losing the meeting is worse.
    - A notification says the models aren't downloaded, and clicking it opens Settings.
    - Transcription then fails as before, but the audio is kept, because retention never deletes audio without a transcript.
    - When a download finishes, every finished meeting with audio but no transcript is queued. A meeting counts as finished when `meta.json` has `stoppedAt`, so a `notes start` recording still running is left alone.
    - The notes window shows **Transcribe and write notes** for any meeting with audio but no transcript, whatever made its transcription fail.
- Step 3 built 2026-12-15:
  - `app/src-tauri/src/connect.rs` and a Claude section at the bottom of Settings. `serde_json` now has `preserve_order`, so the config keeps its key order.
  - Unit tests cover the config merge. Re-serializing a real Claude Desktop config (about 30 KB, with preferences and another server) gave back the same bytes.
  - On this Mac, with the new build in `/Applications` and the `minutely` entry removed: Add, for each client, wrote the entry. The Desktop config differed from the original only in timestamps Claude Desktop had updated itself at launch, and it kept its permissions (0600). A backup was left next to it, and no temporary file. `claude mcp get minutely` showed the user-scope entry.
  - Claude Desktop rewrites the file at launch, but not when it quits. With Add clicked while it was open, the entry survived a quit and reopen, and Claude Desktop started the new `minutely-mcp`. So there's no need to ask the user to quit Claude first.
  - Checkpoint passed 2026-12-15: Claude Desktop and a new Claude Code session both list `minutely` with its three tools. Sessions already open when Add is clicked don't see it until restarted, as Settings says.
- Step 4 built 2026-12-15:
  - The friction log had no issues to fix yet (one clean hour-long call).
  - A new transcription's `whisper.log` holds whisper's messages only, no transcript lines.
  - `app.log` fills in the installed app. Collect logs ran on the 5 latest real sessions: none of their 441 longer transcript, bullet and notes lines, and none of the 13 meeting titles, were in the folder (1,244 transcript lines left out of one old `whisper.log`).
  - First-run Setup with Launch at login unticked beforehand in Settings: after Start, `sfltool dumpbtm` shows Minutely enabled.
  - Still to check: the first run on a clean user account, in step 5.
- Step 5 script built 2026-12-15. The clean-account test is still to do:
  - `scripts/set-version.sh <x.y.z>` writes the version to `tauri.conf.json`, `app/package.json` and its lock file, and the app's `Cargo.toml` and `Cargo.lock`. It takes plain numbers only, since macOS wants them.
  - `scripts/release.sh` builds `target/releases/Minutely-<version>.dmg` and tags `v<version>` locally.
    - It refuses to run if:
      - the tree has changes or untracked files (`templates/` is bundled whole);
      - the version files disagree;
      - the tag already exists.
    - It checks both the built app and the copy inside the dmg:
      - the version;
      - every binary signed by the same Team ID with the hardened runtime;
      - arm64 only, with only system libraries;
      - the microphone entitlement;
      - exactly the committed templates;
      - an Applications link in the dmg.
    - It prints the size, SHA-256, commit, Team ID and whisper.cpp version, for the release notes.
  - `.DS_Store` is now ignored, so Finder's files don't count as untracked.
  - 0.1.1 built: a 7 MB dmg, with no Finder prompt while the dmg was made. `spctl` rejects it, as expected for an app that isn't notarized, so testers need Open Anyway.
  - The signing certificate's name, which anyone can see in the signature, is the Apple ID's email address. The Team ID is in the signature as well.
- Clean-install test 2026-12-15, on the developer's own account instead of a new one:
  - Setup:
    - The app was removed and its permissions reset with `tccutil reset All app.minutely.desktop`.
    - The Application Support folder, models included, was moved aside.
    - Each dmg got a Safari-style quarantine flag.
  - **Gatekeeper blocks the dmg itself**, before the app: "“Minutely-0.1.1.dmg” Not Opened. Apple could not verify “Minutely-0.1.1.dmg” is free of malware that may harm your Mac or compromise your privacy." (Done / Move to Bin). Open Anyway in Privacy & Security gets past it. The app copied from it keeps the quarantine flag.
  - Setup on the empty folder:
    - whisper-cli showed as bundled.
    - Claude Code showed as signed in.
    - Both models downloaded in the app (1,625 MB in about 3 minutes).
    - macOS asked for the microphone, and for system audio at the first recording.
    - Launch at login was on afterwards.
  - Two recordings went through capture and transcription with no speech, so "Nothing was heard" and no notes, as designed. The step from transcript to notes isn't new in this build and wasn't repeated.
  - `whisper.log` held no transcript lines.
  - `claude mcp list` started the quarantined, approved app's `minutely-mcp` (Connected), with no Gatekeeper prompt.
  - Updating to 0.1.2 (dragged over 0.1.1 with Replace) needed Open Anyway twice again, once for the dmg and once for the app. That makes two approvals for every install and update. A zip would need only the app's approval, but the dmg stays because it looks more finished (decided 2026-12-15). The tester guide has to say to expect both. The microphone and system-audio permissions and Launch at login were kept, and so were settings and meetings.
  - Not covered without a new account: a Mac without Homebrew or an existing Claude Code setup. The release script's library check and the "Bundled" check cover the main risk there.
- Step 6 written 2026-12-15: [beta-guide.md](beta-guide.md). It follows the clean-install test: both Open Anyway approvals (dmg and app), each Setup check, the two permission prompts at the first recording, the warnings while recording, Collect logs, and the same two approvals for each update. Its wording is taken from the app. Still to check: a read-through by someone who hasn't seen the app.
