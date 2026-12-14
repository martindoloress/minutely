# Milestone 1: Swift capture spike (macOS, Teams)

Plan for milestone 1 of [scope.md](scope.md).

**Goal:** `notes start` / `notes stop` writes `me.wav` and `others.wav`, then runs whisper.cpp and prints a merged Me/Others transcript.

**Done when:** a 30-minute Teams call transcribes cleanly on the laptop (macOS 27, Apple Silicon).

## Shape of the code

One SwiftPM executable, `notes`, kept separate so it can become the Tauri sidecar in milestone 3:

```
capture/
  Package.swift
  Sources/notes/
    main.swift            # start | stop | transcribe | list-audio-procs
    Session.swift         # session dir, pid file, meta.json
    SystemTap.swift       # Core Audio process tap + aggregate device + IO proc
    MicCapture.swift      # AVAudioEngine input node
    TrackWriter.swift     # AVAudioConverter → 16 kHz mono Int16 WAV
    Transcribe.swift      # runs whisper-cli, reads its JSON output, merges the two tracks
  Info.plist              # NSAudioCaptureUsageDescription + NSMicrophoneUsageDescription, embedded via -sectcreate
```

Each recording gets a session folder: `~/Library/Application Support/Minutely/sessions/2026-12-15_1000/{me.wav, others.wav, meta.json, transcript.txt}`.

**How start and stop work:** `notes start` launches a detached recorder process, writes a PID file and returns. `notes stop` sends SIGTERM, waits for the recorder to finish writing both WAV files, then runs transcription and prints the transcript. `notes start --fg` (Ctrl-C to stop) is for debugging.

## Steps, each with a checkpoint

1. **Toolchain.** Run `brew install whisper-cpp` and download `ggml-large-v3-turbo.bin` and the Silero VAD model `ggml-silero-v5.1.2.bin` (from huggingface.co/ggml-org/whisper-vad) into `~/Library/Application Support/Minutely/models/`. Run `whisper-cli` on any WAV file to confirm Metal is used and to get a speed figure.
2. **Find the Teams audio process (the biggest unknown, so do it first).** Add a `list-audio-procs` command that lists `kAudioHardwarePropertyProcessObjectList` with each process's PID, bundle ID and `kAudioProcessPropertyIsRunningOutput`. Run it during a test call. New Teams (`com.microsoft.teams2`) may play call audio from a helper process rather than `MSTeams`, so tap every process under the Teams bundle prefix.
3. **System tap → `others.wav`.** Port the [AudioCap](https://github.com/insidegui/AudioCap) flow: `CATapDescription` (stereo mixdown, filtered to the Teams processes) → `AudioHardwareCreateProcessTap` → private aggregate device → IO proc → write to file. Add a `--all` flag for a global tap that excludes only our own process. That is the fallback if Teams routing gets in the way, and it is also how to test with YouTube.
   - Checkpoint: a 60-second YouTube clip plays back correctly from `others.wav`.
4. **Mic → `me.wav`.** Use the AVAudioEngine input node and the same `TrackWriter`.
5. **Format and alignment.** Both tracks go through AVAudioConverter (48 kHz float → 16 kHz mono s16). Store each track's first-buffer host time in `meta.json` and pad the later track with silence so both start at t=0. Over 30 minutes, clock drift between the mic and the output device should be well under a second, which is fine for segment-level interleaving. Measure it rather than fix it now.
6. **Permissions.** The binary embeds an Info.plist. A CLI's TCC prompts are attributed to the terminal app, so expect to grant System Audio Recording and Microphone to Terminal/iTerm/Ghostty under Privacy & Security. Write down exactly what appears; milestone 3 needs it.
7. **Stopping cleanly.** Handle SIGTERM/SIGINT so the WAV headers are finalised. Print a warning after 30 seconds of silence on `others`, as a cheap early version of the MVP's warning.
8. **Transcribe and merge.** Run `whisper-cli -m … -oj -l en` on each track (one after the other; running them in parallel on Metal gains little). Sort all segments by start time and label them `Me` / `Others`. Print `[00:03:12] Others: …` and save `transcript.txt`.
9. **Acceptance runs**, in this order: YouTube plus talking (5 min) → a personal Teams call with headphones (10 min) → **a 30-minute Teams call**. Each time, record the transcription time, CPU use and file sizes, and check for dropouts or duplicated lines.

## Risks to watch

- **Teams process routing** (step 2). The fallback is the global tap with `--all`.
- **Echo without headphones.** The mic re-records everyone else and the transcript gets duplicated text. Use headphones for the acceptance run; dedupe is not part of this milestone.
- **Bluetooth headsets** switch to the low-quality hands-free profile when the mic is in use. Test with AirPods.
- **A killed recorder leaves WAV headers corrupt.** Handle the signals, and keep `ffmpeg -i broken.wav fixed.wav` as the recovery step.
- **Consent.** Do the first runs on personal calls, as scope.md says.

## Out of scope for this milestone

Notes generation (milestone 2), UI, hotkeys, auto-stop on silence, audio retention cleanup and Windows.
