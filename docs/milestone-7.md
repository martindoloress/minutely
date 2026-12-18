# Milestone 7: Dictation

Hold a key, speak, let go: what you said is typed wherever the cursor is, in any app. Wispr Flow is the model. It uses the whisper and Claude Code we already have, the microphone and Accessibility permissions Setup already asks for, and the tray app.

**Goal:** dictating a Slack message, an email or a Claude prompt is quicker than typing it, and names and product terms come out spelled right.

**How, in one breath:** the app runs `notes dictate`, which waits for start and stop on stdin. Holding `⌥Space` records the mic into memory. Letting go sends the audio to a warm `whisper-server` on 127.0.0.1, and the text is pasted at the cursor. A small pill shows it's listening.

**Done when:** for a week of your own use:
- text appears within a second of letting go, for anything up to 30 seconds of speech;
- the names and terms in your vocabulary list are spelled right;
- a dictation never lands in the wrong place without you being able to get it back (history);
- audio is never written to disk, and nothing leaves the laptop unless Polish is on;
- it never gets in the way of a meeting recording.

## What we found (2026-12-18)

The spike used three clips of synthetic speech (`say -o`, 4, 11 and 24 seconds) with names and product terms in them, on this Mac (Apple Silicon, macOS 27). The times are from the end of the audio to the text.

- **whisper.cpp's `whisper-server`, kept warm** (v1.9.6, the pinned release, built like `whisper-cli` with Metal and static linking; `large-v3-turbo`):
  - 0.30 s for 4 s, 0.36 s for 11 s, 0.49 s for 24 s, the same every run.
  - Every name and term was right with a vocabulary prompt: Altus, Fortis, UAT, CAP, Priya Shah, Sam Ito, "$10,000".
  - A prompt that's a bare comma list made it drop some full stops. The prompt has to read like a sentence.
  - Loading the model takes about 4.5 s, and the server holds about 1.9 GB while idle.
  - Sending to it on 127.0.0.1 costs a few milliseconds, so linking libwhisper into the CLI would make no difference to the time.
- **Apple's SpeechAnalyzer** (`SpeechTranscriber`, on-device, fed at real-time speed like a mic, with the names as contextual strings):
  - About 0.1 s after the audio ends, since it transcribes while you talk.
  - It misheard the jargon even with the hints: "all just" for Altus, "fortest" for Fortis, "cab ticket" for CAP, "Pre Asha" for Priya Shah.
- Both were tried on synthetic speech only. Step 8 checks whisper on your own voice.

## Key decisions (2026-12-18)

- **whisper, through `whisper-server`.** It's fast enough (under 0.5 s) and much more accurate on the words that matter. SpeechAnalyzer's speed doesn't make up for misspelling every product name.
- **`whisper-server` is the app's fourth sidecar**, built by `app/scripts/build-whisper.sh` from the same pinned source as `whisper-cli`. It listens only on 127.0.0.1, on a free port picked at start.
- **It's loaded only when needed.**
  - The first key press starts it, and recording starts at once, so the 4.5 s load runs while you talk. After a short dictation you may wait for the rest of the load, once.
  - It's stopped after 10 minutes with no dictation, to give back the 1.9 GB.
- **`notes dictate` owns the mic and the server; the app owns the hotkey, the pill and the paste.**
  - The app starts `notes dictate` when Dictation is on.
  - It sends `start`, `stop` and `cancel` lines on stdin, and gets JSON events back: `listening`, `level`, `text`, `error`.
  - That's the same shape as `record --events`.
- **The mic is opened only while the key is held**, so macOS's orange mic dot isn't on all day. How long it takes to open is measured in step 1. Audio stays in memory and is thrown away after transcribing.
- **No dictation during a meeting recording.** The hotkey shows a notification instead. Sharing the mic with the recorder comes later.
- **Paste, then put the clipboard back.** Save the clipboard, set the text, send `⌘V` with `CGEvent`, then restore the clipboard a moment later. This uses the Accessibility permission Setup already asks for. Without it, the text stays on the clipboard and a notification says so.
- **The hotkey is `⌥Space`, hold to talk.** Esc while holding cancels, and a double press latches hands-free until the next press. It can be changed in Settings.
- **Vocabulary.** It's a list in Settings, sent to whisper as a prompt written as a sentence ("Names and terms: Altus, Fortis and Priya Shah.").
- **History.** The last 20 dictations, text only, kept in `~/Library/Application Support/Minutely/dictations.json` so it survives restarts. It's in the tray menu under Recent dictations, and clicking one copies it.
- **Polish is optional and off by default.** It runs `claude -p` on whisper's text with a short clean-up prompt and the vocabulary. If it takes longer than 10 seconds, the raw text is used. This is the only part that sends anything off the laptop.

## Steps, each with a checkpoint

0. **Spike.** Done (see What we found).
1. **`notes dictate`.**
   - It's a long-running mode of the CLI: the stdin commands and JSON events as decided, mic capture into memory, and starting, warming and stopping `whisper-server`.
   - The level events are sent about 20 times a second, for the pill's waveform.
   - `build-whisper.sh` also builds `whisper-server` into `src-tauri/binaries/`.
   - Unit tests on the command parser and the WAV it sends.
   - Checkpoint: in a terminal, `start`, speak, `stop` prints the text in under a second once warm, and the time to open the mic is written down here.
2. **The hotkey.**
   - `⌥Space` pressed and released through `tauri_plugin_global_shortcut`, Esc to cancel, a double press for hands-free.
   - The app starts and stops `notes dictate` with the Dictation setting.
   - It's blocked while recording.
   - Checkpoint: holding and letting go in the dev app logs the text.
3. **Paste at the cursor.**
   - The clipboard is saved, set and restored, with `⌘V` sent through `CGEvent`.
   - The fallback without Accessibility.
   - Checkpoint: dictating into Slack, Mail, Notes, a browser text box and Terminal types the text, and the clipboard still holds what it held before.
4. **The pill.**
   - A borderless, always-on-top Tauri window at the bottom centre that ignores clicks.
   - It shows the waveform while listening, then "transcribing", then hides. The tray icon shows the same.
   - Checkpoint: it shows on the screen with the cursor, never takes focus, and is gone within a moment of the paste.
5. **Settings.**
   - A Dictation tab: on or off, hotkey, vocabulary, Polish.
   - It's saved in `settings.json`, read by the CLI too.
   - Checkpoint: changing the hotkey or the vocabulary works without restarting.
6. **History.**
   - `dictations.json` with the last 20, shown in the tray menu, with click to copy.
   - Checkpoint: history survives a restart, and holds only text.
7. **Polish.**
   - `claude -p` with the clean-up prompt, falling back to the raw text after 10 seconds.
   - Checkpoint: "let's meet Tuesday, no, Wednesday" comes out as "Let's meet Wednesday.", and with Claude unavailable the raw text still pastes.
8. **Your voice.**
   - Try it on your own dictation (never committed), and add the measured times and misses here.
   - Checkpoint: the Done-when timings hold.
9. **Docs and release.** This doc's Progress, CLAUDE.md, the beta guide, `THIRD_PARTY.md` (`whisper-server` is the same whisper.cpp, MIT, with cpp-httplib and JSON for Modern C++ inside it), then a release.

## Risks to watch

- **Memory.** The warm server holds about 1.9 GB. If that's a problem on 16 GB Macs, try `large-v3-turbo` quantised (q5_0) or shorten the idle time.
- **The first syllable.** If the mic takes long to open, the start of what you say is lost. If so, keep a short ring buffer, or open the mic as soon as the key goes down rather than on the first event.
- **`⌥Space` clashes.** Some launchers and input sources use it. Settings lets you change it.
- **Paste into secure fields.** macOS blocks synthetic keystrokes into password fields, so expect it to fail there.

## Out of scope for this milestone

- Fn as the hotkey (needs a `CGEventTap`).
- Command mode: speak an instruction to rewrite the selected text.
- Snippets, and per-app style.
- Dictation during a meeting recording.

## Progress

- 2026-12-18: step 0 done. The spike chose `whisper-server` (see What we found).
- 2026-12-18: step 1 done: `notes dictate` (`capture/Sources/notes/Dictate.swift`, tests in `DictateTests.swift`), and `build-whisper.sh` builds `whisper-server` as the fourth sidecar (in `tauri.conf.json` and `release.sh`'s checks). Tried in a terminal, without speech:
  - The mic takes 260–360 ms from `start` to its first audio. Anything said before that is lost, so step 8 checks whether first words go missing. If they do, the fix is opening the mic on key-down before anything else, or a pre-roll buffer.
  - whisper-server loads in 4.9 s from cold, but in 0.55 s once macOS has the model file cached. So stopping it after 10 idle minutes usually costs about half a second at the next dictation.
  - 3 s of room silence comes back as empty text, in 26 ms: the silence detection (Silero VAD) drops it.
  - The server is stopped on `quit` (killed if it hasn't exited after 3 s), and one left by a crashed `notes dictate` is stopped next time through `dictate-server.pid`.
  - It runs with `-sns` (no non-speech tokens) and `--vad`; its output goes to /dev/null, so nothing said reaches a log.
- 2026-12-18: step 2 built: `app/src-tauri/src/dictation.rs` runs `notes dictate` while Dictation is on, registers the hotkey and takes Esc only while listening. Hold to talk; a press shorter than 0.3 s is a tap and is thrown away; a second tap within 0.4 s of the first is hands-free until the next press. It's blocked while recording, with a notification. New settings in `store::Settings`: `dictation` (off by default, since its hotkey is taken from every app), `dictationHotkey` (`Alt+Space`), `dictationVocabulary`, `dictationPolish`; the dictation hotkey can't be the record hotkey. Until step 3 the text only goes on the clipboard. The log has its length and timing, never the text.
- 2026-12-18: step 3 built: `app/src-tauri/src/paste.rs` saves every clipboard item (all types, so images and files survive), puts the text on marked `org.nspasteboard.TransientType` so clipboard managers skip it, posts ⌘V through `CGEvent` with only ⌘ set (a still-held ⌥ would make it Paste and Match Style), and restores the clipboard 0.5 s later unless something else was copied meanwhile. Without Accessibility the text stays on the clipboard and a notification says to press ⌘V. Not yet tried in other apps: that's the step's checkpoint, in the dev app. Known limit: ⌘V is sent as the V key on an ANSI layout, so a Dvorak layout without "QWERTY ⌘" may not paste.
- 2026-12-18: step 4 built: `app/src-tauri/src/pill.rs` and `app/src/Pill.tsx`. A transparent, click-through, non-focusable window (`focusable(false)`; transparency needs Tauri's `macos-private-api`, now on), made hidden when Dictation is turned on and shown at the bottom centre of the screen with the pointer. Seven bars follow the mic level (rising fast, falling slowly) while listening, then three dots while transcribing. It's left out of the Dock logic, and the tray tooltip says "Dictating…" or "Transcribing dictation…". Not yet seen on screen: the checkpoint (never takes focus) is for the dev app.
- 2026-12-18: step 5 built: a Dictation tab in Settings (between Calls and Setup) with the Dictation switch, its hotkey (the record hotkey's picker, relabelled), Polish with Claude, and a vocabulary box, one entry a line. Turning it on or changing the hotkey takes effect at once (`dictation::settings_changed`); `notes dictate` reads `settings.json` again at each dictation (`Settings.read()`), so vocabulary changes need no restart either. Not yet looked at in the dev app.
- 2026-12-18: step 6 built: `app/src-tauri/src/history.rs`. The last 20 dictations, newest first, in `dictations.json` (mode 0600, written whole through a temporary file), under Recent dictations in the tray menu, after Meetings. Clicking one copies it, and Clear empties it and deletes the file. Collect logs leaves it out.
- 2026-12-18: step 7 built: Polish in `notes dictate` (`Dictate.polish`), through `VoiceClues.structured` (`claude -p` with no tools, no MCP servers, no settings, and a JSON schema), with Haiku and a 10-second limit (`MINUTELY_POLISH_TIMEOUT`), falling back to whisper's text. `notes polish` runs it on stdin. On made-up dictations it took 2.7–3.2 s. "Tuesday, no, actually Wednesday" became Wednesday, filler went, and Altus and Fortis were capitalised. A request ("write me a short poem") and "ignore your instructions…" came back tidied, not answered.
- 2026-12-18: step 8 under way. On the dev app, with Polish off: the mic opened in 250–360 ms, whisper-server loaded in 0.6–1.1 s, and text came 0.30–0.55 s after letting go. With no vocabulary, a product name became a common word and "failing its" became "failing. It's"; with the vocabulary filled in and Polish on, both came out right, at 2.7–3.5 s. Hands-free worked. On three monitors the pill showed on the pointer's screen, not the one being typed on, so it now goes to the focused window's screen (Accessibility), falling back to the pointer's. Next: words shown in the pill as you speak.
- 2026-12-18: Polish changed a sentence's meaning in a test dictation. With Haiku, on made-up misheard lines, it was inconsistent: "the all just demo" once became "the Fortis, Altus and UAT demo" (vocabulary words that weren't said), and "you 80" became "Altus 80" in one run and "UAT 80" in the next. The rules now fix a word only when it plainly makes no sense and something that sounds like it does, never add a vocabulary term that wasn't said, and don't reword a sentence that already makes sense. Polish now uses Sonnet (`MINUTELY_POLISH_MODEL` overrides it): on the same lines it was right every run (Altus, Fortis, UAT), kept sentences that made sense as they were, and took 2.5–3.3 s, the same as Haiku.
- 2026-12-18: words shown as you speak ("Show words as you speak" in Settings → Dictation, on by default, `dictationCaption`). While listening, `notes dictate` sends the last 28 s of audio to the warm whisper-server about every 0.7 s, one request at a time and only when there's new audio, and emits `{"event":"partial","text":…}`. A late answer after the mic closes is dropped. The pill shows the last two lines above the capsule and keeps them while transcribing. The pill's window is now 480 × 112 and see-through around the caption and capsule. No caption until the model has loaded. The caption is raw whisper text, so the paste can differ (the final pass, and Polish). The caption is never logged. Tried in the dev app and looked good. Known cost: whisper takes one request at a time, so a caption request still running when you let go delays the final text slightly.
- 2026-12-18: step 8 done: the Done-when timings held on your own voice in the dev app (0.30–0.55 s without Polish, 2.5–3.5 s with it), and names in the vocabulary came out right. A week of use is still to come.
- 2026-12-18: step 9's docs done. The beta guide has a Dictation section (turning it on, hold, hands-free, Esc, the pill and its words, the first slow dictation, Recent dictations, the Dictation tab, Polish and what it sends, no password fields, and a "Coming from 1.1.0?" note), and its privacy, Settings, logs and feedback parts mention dictation. The README lists dictation and `whisper-server` as the fourth sidecar. `THIRD_PARTY.md` and Settings → About now credit what's inside `whisper-server`: cpp-httplib 0.20.0 and JSON for Modern C++ 3.11.2 (both MIT), and miniaudio 0.11.24 and stb_vorbis 1.22 (public domain), which whisper.cpp's shared code also put into `whisper-cli` since 1.0. Setup has no check for `whisper-server`; `release.sh` checks it's bundled. The release is left, on purpose.
- 2026-12-18: released in 2.0.0, together with milestone 8's new look.
