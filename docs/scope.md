# Bot-free meeting notes app: MVP scope

Dec 13, 2026 · @Martin

## Goal and scope

The MVP records a meeting from your own machine (your mic plus the meeting app's audio), transcribes it, and turns your rough notes plus the transcript into clean meeting notes. No bot joins the call, and it works with any app: Teams, Zoom, Meet, Slack huddles.

**Users:** you first, then the two Wispr Flow fans on your team as testers.

**In scope**

- Start/stop recording from a tray or menu-bar icon
- Capture mic + system audio as two separate tracks (you vs. everyone else)
- Transcribe after the meeting (live transcription is a later milestone)
- Summarise into notes using a template: summary, decisions, action items with owners
- Store everything locally, searchable by date and title

**Not in scope for the MVP**

- Calendar integration, auto-detect meeting start, speaker names (beyond Me / Others)
- Sharing, team workspaces, sync, accounts, billing
- Dictation (Wispr Flow's main feature). It reuses the same audio + Whisper engine, so it's a cheap add later
- Niche templates (e.g. accountants). Templates are plain prompt files, so they slot in later without touching the engine

## The UI: three small surfaces

The MVP ships with a small UI. A throwaway CLI spike comes first, only to prove capture and transcription on your machine; nobody else ever uses it.

| Surface | What it does | Why it matters |
| --- | --- | --- |
| Tray / menu-bar icon | Start, Stop, a red "recording" state, Open notes | You start it in two seconds before a call. The visible indicator is also your consent signal |
| Scratchpad window | Type rough bullets during the meeting, timestamped | Granola's real trick: the AI expands *your* bullets using the transcript, so the notes match what you cared about |
| Notes list + viewer | Past meetings by date, the generated notes, the transcript, Copy as Markdown | Where the value is read and pasted into Teams, Jira or email |

Settings stay minimal: which model to use (local or cloud), API key, template choice. No dashboards, no accounts.

## User workflow

The user sets it up once, then each meeting is one click to start and one to stop; a minute or two later the notes arrive on their own, written by Claude Code signed in with your seat. Everything lands as a Markdown file.

&#91;embedded content: user workflow · setup, each meeting, finding notes later\]

The app has no main window. It lives in the tray (Windows) or menu bar (macOS), and every path starts from that icon.

### Step by step

1. **Launch.** The installer adds the app to startup, so it is already in the menu bar after login. First run opens a one-page setup: grant microphone and system-audio permission (macOS shows its own prompts), pick the notes folder, and check that Claude Code is installed and signed in. After that, the menu-bar icon is the whole app.
2. **Start recording.** Click the icon and choose *Start recording*, or press a global hotkey (`Cmd+Shift+R`). The title defaults to the date and time ("2026-12-15 10:00") and can be renamed later. The icon turns red and a small scratchpad window opens.
3. **During the meeting.** Type rough bullets in the scratchpad; each is timestamped so Claude can match it to the transcript. If no system audio arrives for 30 seconds, the icon shows a warning, which catches the "recorded only my own mic" failure early.
4. **Stop.** *Stop* in the menu, the same hotkey, or closing the scratchpad. A safety net auto-stops after 10 minutes of silence for when you forget.
5. **Processing.** Whisper transcribes locally, then the app runs your installed Claude Code headless (`claude -p`) with the template, transcript and bullets. Claude Code uses your own seat. The icon shows a spinner; jobs queue if you start another meeting.
6. **Notes ready.** A desktop notification says "Notes ready: Standup". Clicking it opens the viewer with three tabs: Notes, Transcript, My bullets. Edit, copy as Markdown, or regenerate with another template.
7. **Fallback.** If Claude Code isn't installed or the call fails, the viewer shows the transcript with a *Copy for Claude* button instead: paste into Claude, paste the notes back, save.
8. **Find it later.** Menu-bar icon, then *Open notes*: a list grouped by day with a search box across titles, notes and transcripts.

### Where it saves

| What | Where | Kept |
| --- | --- | --- |
| Notes | One Markdown file per meeting in the chosen folder, default `Documents/Meeting Notes/2026-12-15 Standup.md` | Until you delete it |
| Transcript + your bullets | Inside the same Markdown file, under the notes | Until you delete it |
| Search index | SQLite + FTS5 in the app data folder, rebuilt from the Markdown files if lost | Always |
| Raw audio | App data folder (`%APPDATA%` / `~/Library/Application Support`) | 7 days, then deleted |

Markdown files as the source of truth means notes open in VS Code, Obsidian or OneNote, back up with whatever already backs up Documents, and survive the app being uninstalled.

## Architecture

Everything runs on the laptop by default: capture two audio tracks, transcribe locally with Whisper, summarise with an LLM, store in SQLite. Cloud is an optional, swappable piece behind an interface, not a dependency.

&#91;embedded content: architecture · capture, transcribe, notes, store\]

Capture is the only part written twice (Windows and macOS); transcription and the notes model are swappable between local and cloud.

### 1. Capture (the only OS-specific part)

Record the mic and the system output as **two separate tracks**. That gives you "Me vs Others" speaker labels for free, without diarization.

| OS | System audio | Mic | Permission | Notes |
| --- | --- | --- | --- | --- |
| Windows 10/11 | WASAPI loopback on the default output device | WASAPI capture | None | Simplest platform. Process loopback (Win 11) can capture just Teams/Zoom if you want to exclude other apps |
| macOS 14.4+ | [Core Audio process taps](https://github.com/insidegui/AudioCap) | AVAudioEngine / Core Audio | `NSAudioCaptureUsageDescription` in Info.plist, user prompt on first record | Poorly documented and fiddly (tap, aggregate device, IO proc). Budget extra time. ScreenCaptureKit is the fallback for older macOS but asks for Screen Recording permission |

Record at 16 kHz mono WAV per track, which is what Whisper wants. Recommend headphones: on speakers, your mic re-records the other people and you get duplicated text.

### 2. Transcription

| Option | Privacy | Cost | Quality / speed | Verdict |
| --- | --- | --- | --- | --- |
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp/releases) local (v1.9.x), `large-v3-turbo` model | Audio never leaves the laptop | Free | Very good English. Fast on Apple Silicon (Metal) and on Windows with a GPU (Vulkan/CUDA); slow on CPU-only laptops | **MVP default** |
| Azure AI Speech, [fast transcription](https://learn.microsoft.com/en-au/Azure/ai-services/speech-service/fast-transcription-create) | Leaves the device, stays in your Azure tenant | Pay per audio hour | Fast, built-in diarization | Good cloud option, and AZ-204 relevant |
| OpenAI / Azure OpenAI transcription models | Leaves the device | Token-priced audio | Strong accuracy; the [diarize model is already marked deprecated](https://developers.openai.com/api/docs/models/gpt-4o-transcribe-diarize), so check what replaces it before building on it | Optional |

Put it behind one interface (`Transcriber.transcribe(track) -> segments[]`) so local vs cloud is a setting.

### 3. Notes generation

Input: the merged transcript (timestamps, Me/Others labels) plus your scratchpad bullets. The template is a plain Markdown prompt file: summary, decisions, action items (owner, due), open questions. Templates as files is what later makes niche versions (e.g. accountants) a content change, not a code change.

The app runs the user's installed Claude Code headless (claude -p) to write the notes, the same pattern Amp uses for its Claude subscription mode. Claude Code signs in with the user's own Premium seat; the app never handles a claude.ai login, which Anthropic's terms forbid. Fallback: a Copy for Claude button for anyone without Claude Code. Later, a local MCP server (list\_meetings, get\_transcript, save\_notes) lets Claude Desktop query past meetings.

### 4. Storage

Notes and transcripts are Markdown files in a folder you choose (see Where it saves); SQLite with FTS5 is only the search index. Audio files go in the app data folder and are deleted after N days by default (7 is a sensible start). Rely on BitLocker/FileVault for encryption at rest, and keep API keys in the OS keychain, never in a config file.

## Stack recommendation

**Recommended: Tauri 2 with a React + TypeScript UI and a Rust core** (Tauri is at [v2.13.0](https://tauri.app/release/core/), Nov 2026). Your React skills cover the whole UI, tray support is built in on both OSes, and installers are around 10 MB instead of 150 MB. The cost is Rust for the audio + Whisper core, which is a real learning curve but a small, contained one.

| Option | UI | Audio + Whisper | Cross-platform tray | Footprint | Main trade-off |
| --- | --- | --- | --- | --- | --- |
| **Tauri 2 + React** | React/TS (your strength) | Rust: `cpal` for mic and Windows loopback, `whisper-rs` bindings; macOS tap via a small Swift helper if the Rust bindings fight you | Built in | \~10 MB | New language (Rust) for the core |
| Electron + React | React/TS | Node native addons or shelling out to whisper.cpp; macOS system audio still needs native code | Built in | \~150 MB, heavier RAM | Easiest UI, but you still write native audio code, just with more glue |
| Avalonia + .NET | XAML (C#) | NAudio makes Windows loopback a few lines; Whisper.net bindings; macOS capture needs native interop | Supported | Medium | Fastest on Windows in your best language, but macOS capture is the hard part and C# helps least there |
| .NET MAUI / WinUI 3 | XAML | As above | Weak (MAUI) / Windows only (WinUI) | Medium | Not a fit for a cross-platform tray app |

**If you'd rather stay in C#:** Avalonia is the honest alternative. You'll ship Windows faster and hit the same macOS wall later.

**Where .NET still lives:** the optional cloud backend (milestone 5) is ASP.NET Core, so the project still builds your Azure/.NET roadmap. The desktop app is deliberately not where you learn Azure.

**Decision for a macOS-first build:** write the macOS capture as a small Swift command-line helper (based on the AudioCap sample) that Tauri launches as a sidecar and that streams two WAV files. Swift is the language Apple's Core Audio tap examples are written in; Rust only does the glue, whisper.cpp and the storage. C# would need native interop for the same APIs, so it saves no time on macOS.

## Milestones

The MVP is milestones 1 to 3: two short CLI spikes to de-risk the engine, then the tray app with its UI. Milestones 1 to 4 keep all data on the laptop; milestone 5 is the Azure learning track.

1. **Capture spike (CLI, your own OS).** `notes start` / `notes stop` writes `me.wav` and `others.wav`, then runs whisper.cpp and prints a merged Me/Others transcript.
   - Done when: a 30-minute Teams call transcribes cleanly on your laptop.
   - You learn: audio basics (sample rates, buffers, loopback), native interop.
2. **Notes from the CLI.** Pipe the transcript and template prompt into claude -p and save the result as one Markdown file per meeting.
   - Done when: you'd paste the notes into Teams without editing much.
   - You learn: prompt design, evaluating output quality on real data.
3. **Tray app (Tauri + React): the MVP.** Menu-bar Start/Stop, scratchpad, notes list, automatic notes via Claude Code with a Copy for Claude fallback, SQLite search index. Then a local MCP server so Claude Desktop can search past meetings. Port the capture module to the second OS.
   - Done when: you use it daily for a week instead of the CLI.
   - You learn: Tauri, Rust, Swift interop, macOS permissions, building an MCP server.
4. **Team beta.** GitHub Actions matrix build (`windows-latest`, `macos-latest`), code signing and macOS notarization, auto-update, a release pipeline. Hand it to your two colleagues.
   - Done when: they install it without your help and keep using it.
   - You learn: CI/CD, signing, release and rollback for desktop apps.
5. **Optional Azure backend.** ASP.NET Core API on Container Apps, Blob Storage for audio, Service Bus queue for transcription jobs, Key Vault and managed identity, Bicep for all of it, OpenTelemetry into App Insights. Only for meetings you're allowed to upload (personal calls, or once the company approves).
   - You learn: most of your Azure / IaC / observability / queues roadmap, on a real workload.
6. **Later:** live transcription, dictation (same engine), calendar auto-start, niche templates if you decide to sell.

## Using it at work

Get your manager's OK, and IT/security's if your company has an AI or recording-tools policy, before recording any work meeting. Build and test it on personal calls first.

- **Consent.** Tell people you're taking AI notes, every time. In Australia, recording laws differ by state and some require every party's consent, so check your state's rules (this isn't legal advice). The tray's red indicator and a habit of saying it out loud cover most of this.
- **Data stays local by default.** Local Whisper and local storage mean nothing leaves the laptop. Any cloud step (transcription or LLM) goes only through a company-approved account, never a personal API key.
- **Retention.** Delete raw audio after a few days; keep transcripts and notes. Less stored audio means less to leak.
- **Endpoint security.** An unsigned app that captures audio can trip your company's antivirus/EDR. Signing (milestone 4) and a heads-up to IT avoid an awkward conversation.
- **Secrets.** API keys in the OS keychain, never in code, config files or the repo.

## Open questions

- [x] Meeting app: Microsoft Teams. Capture is tested against Teams first, and the macOS tap can target the Teams process only.
- [x] Your laptop: macOS on Apple Silicon. Milestone 1 starts on macOS; local Whisper with Metal is fast enough, so the cloud transcription option isn't needed.
- [x] Approved LLM: the company uses Claude, so notes generation calls the Claude API through a company-approved account. Claude doesn't take audio, so transcription stays local with Whisper.
- [ ] The company has claude.ai seats only, no API key. \[Anthropic doesn't allow third-party apps to sign in with claude.ai accounts\](https://code.claude.com/docs/en/legal-and-compliance), so OAuth isn't an option. Decided: the app runs each user's installed Claude Code (claude -p) for automatic notes, with Copy for Claude as the fallback.
- [x] Language: Tauri with a Swift helper for macOS capture (see Stack recommendation).

## Sources

- [AudioCap: macOS Core Audio process tap sample](https://github.com/insidegui/AudioCap)
- [Tauri core releases](https://tauri.app/release/core/)
- [whisper.cpp releases](https://github.com/ggml-org/whisper.cpp/releases)
- [Azure AI Speech fast transcription](https://learn.microsoft.com/en-au/Azure/ai-services/speech-service/fast-transcription-create)
- [OpenAI gpt-4o-transcribe-diarize model page](https://developers.openai.com/api/docs/models/gpt-4o-transcribe-diarize)
