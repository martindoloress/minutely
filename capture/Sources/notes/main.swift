import Foundation

let usage = """
usage: notes <command>

  start [--fg] [--all]   start recording. Detached by default; --fg records in the
                         foreground (Ctrl-C stops and transcribes).
                         --all taps every app's output instead of just Teams.
  stop [--no-notes]      stop the recording, transcribe it, print the transcript,
                         then write meeting notes with Claude Code
  transcribe <session> [--json]
                         (re)transcribe a session folder
  diarize <session> [--json]
                         tell the voices on the other side apart and write them to
                         the session's speakers.json. transcribe does this itself
                         when the speaker separation model is there (turn it off
                         with MINUTELY_DIARIZE=0)
  names <session> [--json]
                         name those voices again from the session's teams.jsonl and
                         rebuild the transcript, without whisper or the audio.
                         transcribe does this itself too
  waveform <session> [--json]
                         work out the meeting's waveform (who talked when, and how
                         loud) and save it as waveform.json. transcribe does this
                         itself; this is for a meeting from before, while its audio
                         is still there
  voices <session> [--json]
                         list those voices with their names and longest lines
  name <session> [--json]
                         say who they are, as JSON on stdin, and rebuild the
                         transcript: {"picks": [{"id": 1, "name": "Ana Ruiz"},
                         {"id": 2, "sameAs": 1}, {"id": 3}]}. With neither, the voice
                         isn't known. Nothing else changes a voice you've picked
  clues <session> [--model name] [--json]
                         show which unnamed voices Claude can name from what was
                         said, and the lines that prove it, without saving.
                         summarise does this itself, and saves it (turn it off
                         with MINUTELY_CLUES=0)
  guesses <session> [--model name] [--json]
                         show who Claude would guess the voices still unnamed are,
                         and why, without saving. summarise does this after clues,
                         and saves it (turn it off with MINUTELY_GUESSES=0)
  summarise <session> [--template name] [--model name] [--json]
                         write meeting notes for a session with Claude Code
                         (claude -p). Default template "default", model "sonnet".
  dictate                used by the app for dictation: start, stop, cancel, warm and
                         quit on stdin, one a line; JSON events on stdout. Audio is
                         kept in memory and transcribed by a warm whisper-server
  polish                 tidy dictated text on stdin with Claude, as dictation's
                         Polish setting does, and print it
  record --events [--session dir] [--all] [--event-json doc]
                         used by the app: record in the foreground, print JSON events
                         on stdout, stop on a "stop" line on stdin or when stdin closes.
                         --event-json is the session's event.json, already picked,
                         so there's no calendar lookup

  --json ends the command with one JSON result line on stdout instead of the
  usual output: {"ok": true, ...} or {"ok": false, "error": "..."} (exit 1).
  prompt <session> [--template name]
                         print the full notes prompt, e.g. to paste into claude.ai:
                         notes prompt <session> | pbcopy
  save <session> [--json] write notes read from stdin (e.g. pasted from claude.ai)
                         as the session's meeting file
  templates              list the note templates, one name per line
  calendar [--from <time>] [--to <time>] [--at <time>] [--json]
                         list your calendar events (today by default) through
                         Claude's Microsoft 365 connector, and mark the one a
                         recording started at --at (default now) would pick.
                         Times: HH:mm, yyyy-MM-dd HH:mm or ISO 8601.
                         With --session <dir>, writes the pick to that session's
                         event.json instead (the recorder does this as it starts)
  check [--json] [--ask-microphone] [--ask-accessibility]
                         check permissions, whisper-cli, the models, Claude Code's
                         login and the notes folder, each with a hint to fix it
  models [--download] [--events]
                         show whether the Whisper, voice detection and speaker
                         separation models are in place; --download fetches the missing ones (pinned URLs,
                         SHA-256 checked). --events prints JSON lines, and closing
                         stdin cancels.
  watch [--json]         report when Teams starts and stops using the microphone
                         (nothing is recorded). --json prints JSON lines and
                         exits when stdin closes.
  tiles                  print whose Teams tile is lit up as speaking, as a recording
                         saves it in teams.jsonl (nothing is recorded; needs
                         Accessibility; recordings skip it with MINUTELY_TEAMS_NAMES=0)
  list-audio-procs       list processes known to Core Audio (Teams rows marked with *)
"""

func fail(_ message: String) -> Never {
    eprint("notes: \(message)\n")
    exit(1)
}

func isAlive(_ pid: Int32) -> Bool { kill(pid, 0) == 0 || errno == EPERM }

func listAudioProcs() throws {
    let procs = try AudioProcess.all().sorted { ($0.isRunningOutput ? 0 : 1, $0.pid) < ($1.isRunningOutput ? 0 : 1, $1.pid) }
    let teams = Set(try AudioProcess.teams().map(\.objectID))
    print("   OBJ    PID  OUT  IN  NAME                       BUNDLE")
    for p in procs {
        let mark = teams.contains(p.objectID) ? "*" : " "
        print(String(format: "%@%5u %6d  %@  %@  %@  %@", mark, p.objectID, p.pid,
                     p.isRunningOutput ? " ● " : " · ", p.isRunningInput ? "●" : "·",
                     p.name.padding(toLength: 25, withPad: " ", startingAt: 0), p.bundleID))
    }
}

/// Seconds rounded to a tenth, for JSON output.
func tenths(_ seconds: Double) -> Double { (seconds * 10).rounded() / 10 }

func transcribeAndPrint(_ session: URL, json: Bool = false) {
    let started = Date()
    do {
        let transcript = try Transcriber.run(session: session, onVoices: { if json { emit(["stage": "voices"]) } })
        if json {
            emit(["ok": true, "transcript": session.appendingPathComponent("transcript.txt").path,
                  "seconds": tenths(Date().timeIntervalSince(started)),
                  "empty": transcript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty])
            return
        }
        print(transcript, terminator: "")
        fflush(stdout) // stdout is buffered when piped; finish it before the stderr messages
        eprint("Saved \(session.appendingPathComponent("transcript.txt").path)\n")
    } catch {
        if json {
            emit(["ok": false, "error": error.localizedDescription])
            exit(1)
        }
        fail("\(error.localizedDescription)")
    }
}

/// Writes the notes. With `soft`, a failure is reported but doesn't fail the
/// command (used after `stop`, where the recording and transcript matter most).
func summarise(_ session: URL, options: Notes.Options, soft: Bool, json: Bool = false) {
    do {
        let summary = try Notes.summarise(session: session, options: options)
        if json {
            emit(["ok": true, "file": summary.file.path, "title": summary.title.map { $0 as Any } ?? NSNull(), "seconds": tenths(summary.seconds),
                  "cost_usd": summary.costUSD.map { $0 as Any } ?? NSNull(), "unnamed": WhosWho.unnamed(session: session),
                  "guessed": WhosWho.guessed(session: session)])
            return
        }
        print("\nNotes: \(summary.file.path)")
    } catch {
        let fallbackHelps = (error as? NotesError)?.fallbackHelps ?? true
        if json {
            emit(["ok": false, "error": error.localizedDescription, "fallback_helps": fallbackHelps])
            exit(1)
        }
        var message = "notes: \(error.localizedDescription)\n"
        if fallbackHelps {
            message += Notes.fallbackHint.replacingOccurrences(of: "<session>", with: "\"\(session.path)\"") + "\n"
        }
        eprint(message)
        if !soft { exit(1) }
    }
}

/// `notes start`: launch `notes record` detached and wait until it is recording.
func startDetached(all: Bool) throws {
    if let info = RecorderInfo.load(), isAlive(info.pid) {
        fail("already recording (pid \(info.pid), \(info.session)). Run `notes stop` first.")
    }
    RecorderInfo.remove()
    let session = try Paths.newSession()
    let logURL = session.appendingPathComponent("recorder.log")
    FileManager.default.createFile(atPath: logURL.path, contents: nil)
    let logHandle = try FileHandle(forWritingTo: logURL)

    let p = Process()
    p.executableURL = URL(fileURLWithPath: Bundle.main.executablePath ?? CommandLine.arguments[0])
    p.arguments = ["record", "--detached", "--session", session.path] + (all ? ["--all"] : [])
    p.standardInput = FileHandle.nullDevice
    p.standardOutput = logHandle
    p.standardError = logHandle
    try p.run()

    // Wait for the recorder to report it is running (permission prompts can take a while).
    let deadline = Date().addingTimeInterval(120)
    while Date() < deadline {
        if let info = RecorderInfo.load(), info.pid == p.processIdentifier {
            print("Recording (pid \(info.pid)). Session: \(session.path)\nStop with: notes stop")
            return
        }
        if !p.isRunning {
            let log = (try? String(contentsOf: logURL, encoding: .utf8)) ?? ""
            fail("recorder exited (status \(p.terminationStatus)):\n\(log)")
        }
        usleep(200_000)
    }
    p.terminate()
    fail("recorder did not start within 2 minutes; see \(logURL.path)")
}

/// `notes record --events`: everything, errors included, is reported as JSON lines on stdout.
func recordWithEvents(session path: String?, all: Bool, eventJSON: String?) -> Never {
    func failEvent(_ message: String) -> Never {
        emit(["event": "error", "message": message])
        eprint("notes: \(message)\n")
        exit(1)
    }
    var preset: [String: Any]?
    if let eventJSON {
        guard let doc = (try? JSONSerialization.jsonObject(with: Data(eventJSON.utf8))) as? [String: Any],
              doc["version"] as? Int == 1 else { failEvent("--event-json isn't an event.json document") }
        preset = doc
    }
    if let info = RecorderInfo.load(), isAlive(info.pid) {
        failEvent("already recording (pid \(info.pid), \(info.session)). Stop that recording first.")
    }
    let session: URL
    do {
        if let path {
            session = URL(fileURLWithPath: path, isDirectory: true)
            try FileManager.default.createDirectory(at: session, withIntermediateDirectories: true)
        } else {
            session = try Paths.newSession()
        }
    } catch {
        failEvent("can't create the session folder: \(error.localizedDescription)")
    }
    let logURL = session.appendingPathComponent("recorder.log")
    FileManager.default.createFile(atPath: logURL.path, contents: nil)
    logFile = try? FileHandle(forWritingTo: logURL)
    do {
        try Recorder(session: session, all: all, events: true, preset: preset).run {}
    } catch {
        // Nothing was recorded, so don't leave an empty session behind.
        if path == nil { try? FileManager.default.removeItem(at: session) }
        failEvent(error.localizedDescription)
    }
}

func stop(notes: Notes.Options?) {
    guard let info = RecorderInfo.load() else { fail("not recording") }
    let session = URL(fileURLWithPath: info.session)
    if isAlive(info.pid) {
        kill(info.pid, SIGTERM)
        let deadline = Date().addingTimeInterval(15)
        while isAlive(info.pid), Date() < deadline { usleep(100_000) }
        if isAlive(info.pid) { fail("recorder (pid \(info.pid)) did not stop; see \(info.session)/recorder.log") }
    } else {
        eprint("notes: recorder was not running; transcribing what was saved\n")
        RecorderInfo.remove()
    }
    transcribeAndPrint(session)
    if let notes { summarise(session, options: notes, soft: true) }
}

// A closed stdout or stderr (the app quit) must not kill a recorder before it has
// finished its WAV files: write errors are ignored instead.
signal(SIGPIPE, SIG_IGN)

let args = Array(CommandLine.arguments.dropFirst())
let flags = Set(args.dropFirst().filter { $0.hasPrefix("--") })

func value(_ flag: String) -> String? {
    guard let i = args.firstIndex(of: flag) else { return nil }
    guard i + 1 < args.count, !args[i + 1].hasPrefix("--") else { fail("\(flag) needs a value") }
    return args[i + 1]
}

var notesOptions: Notes.Options {
    var o = Notes.Options()
    if let t = value("--template") { o.template = t }
    if let m = value("--model") { o.model = m }
    return o
}

/// The session folder argument: the first argument after the command that isn't a flag or a flag's value.
func sessionArg(_ command: String) -> URL {
    var rest = Array(args.dropFirst())
    while let i = rest.firstIndex(where: { $0.hasPrefix("--") }) {
        let takesValue = ["--template", "--model"].contains(rest[i])
        rest.removeSubrange(i..<min(rest.count, i + (takesValue ? 2 : 1)))
    }
    guard let path = rest.first else { fail("usage: notes \(command) <session folder>") }
    return URL(fileURLWithPath: path, isDirectory: true)
}
do {
    switch args.first {
    case "start":
        if flags.contains("--fg") {
            let session = try Paths.newSession()
            let options = notesOptions
            try Recorder(session: session, all: flags.contains("--all")).run {
                transcribeAndPrint(session)
                summarise(session, options: options, soft: true)
            }
        } else {
            try startDetached(all: flags.contains("--all"))
        }
    case "record" where flags.contains("--events"): // the app's sidecar
        recordWithEvents(session: value("--session"), all: flags.contains("--all"), eventJSON: value("--event-json"))
    case "record": // internal: the detached recorder started by `notes start`
        if flags.contains("--detached") {
            setsid()
            signal(SIGHUP, SIG_IGN)
        }
        guard let i = args.firstIndex(of: "--session"), i + 1 < args.count else { fail("record needs --session") }
        try Recorder(session: URL(fileURLWithPath: args[i + 1]), all: flags.contains("--all")).run {}
    case "stop":
        stop(notes: flags.contains("--no-notes") ? nil : notesOptions)
    case "transcribe":
        transcribeAndPrint(sessionArg("transcribe"), json: flags.contains("--json"))
    case "diarize":
        Diarizer.command(sessionArg("diarize"), json: flags.contains("--json"))
    case "names":
        VoiceNames.command(sessionArg("names"), json: flags.contains("--json"))
    case "waveform":
        Waveform.command(sessionArg("waveform"), json: flags.contains("--json"))
    case "voices":
        WhosWho.voicesCommand(sessionArg("voices"), json: flags.contains("--json"))
    case "name":
        WhosWho.nameCommand(sessionArg("name"), json: flags.contains("--json"))
    case "clues":
        VoiceClues.command(sessionArg("clues"), model: value("--model") ?? VoiceClues.model, json: flags.contains("--json"))
    case "guesses":
        VoiceGuesses.command(sessionArg("guesses"), model: value("--model") ?? VoiceGuesses.model, json: flags.contains("--json"))
    case "summarise", "summarize":
        summarise(sessionArg("summarise"), options: notesOptions, soft: false, json: flags.contains("--json"))
    case "prompt":
        print(try Notes.pastePrompt(session: sessionArg("prompt"), template: notesOptions.template), terminator: "")
    case "save":
        let session = sessionArg("save")
        let input = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
        do {
            let summary = try Notes.save(session: session, notes: input)
            if flags.contains("--json") {
                emit(["ok": true, "file": summary.file.path, "title": summary.title.map { $0 as Any } ?? NSNull()])
            } else {
                print("Notes: \(summary.file.path)")
            }
        } catch {
            if flags.contains("--json") {
                emit(["ok": false, "error": error.localizedDescription])
                exit(1)
            }
            fail(error.localizedDescription)
        }
    case "templates":
        print(Notes.templateNames().joined(separator: "\n"))
    case "calendar":
        if let session = value("--session") {
            CalendarLookup.forSession(URL(fileURLWithPath: session, isDirectory: true), at: value("--at"))
        }
        CalendarLookup.run(from: value("--from"), to: value("--to"), at: value("--at"), json: flags.contains("--json"))
    case "dictate":
        Dictate.run()
    case "polish":
        let input = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
        let vocabulary = Settings.read().dictationVocabulary ?? []
        guard let polished = Dictate.polish(input.trimmingCharacters(in: .whitespacesAndNewlines), vocabulary: vocabulary) else {
            fail("Claude couldn't polish it; see the log above")
        }
        print(polished)
    case "check":
        Check.run(json: flags.contains("--json"), askMicrophone: flags.contains("--ask-microphone"),
                  askAccessibility: flags.contains("--ask-accessibility"))
    case "models":
        Models.run(download: flags.contains("--download"), events: flags.contains("--events"))
    case "watch":
        Watch.run(json: flags.contains("--json"))
    case "tiles":
        TeamsTiles.command()
    case "list-audio-procs":
        try listAudioProcs()
    default:
        print(usage)
        exit(args.isEmpty ? 0 : 2)
    }
} catch {
    fail(error.localizedDescription)
}
