import Foundation

let usage = """
usage: notes <command>

  start [--fg] [--all]   start recording. Detached by default; --fg records in the
                         foreground (Ctrl-C stops and transcribes).
                         --all taps every app's output instead of just Teams.
  stop [--no-notes]      stop the recording, transcribe it, print the transcript,
                         then write meeting notes with Claude Code
  transcribe <session>   (re)transcribe a session folder
  summarise <session> [--template name] [--model name]
                         write meeting notes for a session with Claude Code
                         (claude -p). Default template "default", model "sonnet".
  prompt <session> [--template name]
                         print the full notes prompt, e.g. to paste into claude.ai:
                         notes prompt <session> | pbcopy
  list-audio-procs       list processes known to Core Audio (Teams rows marked with *)
"""

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("notes: \(message)\n".utf8))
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

func transcribeAndPrint(_ session: URL) {
    do {
        let transcript = try Transcriber.run(session: session)
        print(transcript, terminator: "")
        fflush(stdout) // stdout is buffered when piped; finish it before the stderr messages
        FileHandle.standardError.write(Data("Saved \(session.appendingPathComponent("transcript.txt").path)\n".utf8))
    } catch {
        fail("\(error.localizedDescription)")
    }
}

/// Writes the notes. With `soft`, a failure is reported but doesn't fail the
/// command (used after `stop`, where the recording and transcript matter most).
func summarise(_ session: URL, options: Notes.Options, soft: Bool) {
    do {
        let file = try Notes.summarise(session: session, options: options)
        print("\nNotes: \(file.path)")
    } catch {
        var message = "notes: \(error.localizedDescription)\n"
        if (error as? NotesError)?.fallbackHelps ?? true {
            message += Notes.fallbackHint.replacingOccurrences(of: "<session>", with: "\"\(session.path)\"") + "\n"
        }
        FileHandle.standardError.write(Data(message.utf8))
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

func stop(notes: Notes.Options?) {
    guard let info = RecorderInfo.load() else { fail("not recording") }
    let session = URL(fileURLWithPath: info.session)
    if isAlive(info.pid) {
        kill(info.pid, SIGTERM)
        let deadline = Date().addingTimeInterval(15)
        while isAlive(info.pid), Date() < deadline { usleep(100_000) }
        if isAlive(info.pid) { fail("recorder (pid \(info.pid)) did not stop; see \(info.session)/recorder.log") }
    } else {
        FileHandle.standardError.write(Data("notes: recorder was not running; transcribing what was saved\n".utf8))
        RecorderInfo.remove()
    }
    transcribeAndPrint(session)
    if let notes { summarise(session, options: notes, soft: true) }
}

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
        transcribeAndPrint(sessionArg("transcribe"))
    case "summarise", "summarize":
        summarise(sessionArg("summarise"), options: notesOptions, soft: false)
    case "prompt":
        print(try Notes.pastePrompt(session: sessionArg("prompt"), template: notesOptions.template), terminator: "")
    case "list-audio-procs":
        try listAudioProcs()
    default:
        print(usage)
        exit(args.isEmpty ? 0 : 2)
    }
} catch {
    fail(error.localizedDescription)
}
