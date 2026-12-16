import ApplicationServices
import AVFoundation
import Foundation

/// `notes check`: is everything the app needs in place? Each check finds things
/// the same way the commands that use them do, so it reports what a recording,
/// transcription or notes job would actually get.
///
/// States: `ok`; `problem` (something to fix before it works); `ask` (fine, but
/// macOS hasn't asked yet: it will on first use, or now with an action);
/// `unknown` (can't tell until the first recording).
enum Check {
    struct Result {
        var id: String
        var name: String
        var state: String
        var detail: String
        var hint: String? = nil
        /// Something the app can do about it: allow-microphone, microphone-settings, audio-settings, allow-accessibility.
        var action: String? = nil
        /// For `download-models`: how much there is to download.
        var downloadBytes: Int64? = nil

        var json: [String: Any] {
            var d: [String: Any] = ["id": id, "name": name, "state": state, "detail": detail]
            if let hint { d["hint"] = hint }
            if let action { d["action"] = action }
            if let downloadBytes { d["download_bytes"] = downloadBytes }
            return d
        }
    }

    static func all(askMicrophone: Bool, askAccessibility: Bool) -> [Result] {
        [microphone(ask: askMicrophone), systemAudio(), teamsNames(ask: askAccessibility), whisper(), model(), vadModel(), voicesModel(), claude(), calendar(), notesFolder()]
    }

    static func run(json: Bool, askMicrophone: Bool, askAccessibility: Bool) {
        let results = all(askMicrophone: askMicrophone, askAccessibility: askAccessibility)
        if json {
            emit(["checks": results.map(\.json)])
            return
        }
        for r in results {
            let mark = ["ok": "✓", "problem": "✗", "ask": "?", "unknown": "?"][r.state] ?? "?"
            print("\(mark) \(r.name): \(r.detail)")
            if let hint = r.hint { print("    \(hint)") }
        }
        if results.contains(where: { $0.state == "problem" }) { exit(1) }
    }

    // MARK: permissions

    /// The sidecar's permission is the app's: macOS asks on behalf of the app that started it.
    static func microphone(ask: Bool) -> Result {
        var status = AVCaptureDevice.authorizationStatus(for: .audio)
        if ask && status == .notDetermined {
            let done = DispatchSemaphore(value: 0)
            AVCaptureDevice.requestAccess(for: .audio) { _ in done.signal() }
            done.wait()
            status = AVCaptureDevice.authorizationStatus(for: .audio)
        }
        let name = "Microphone"
        switch status {
        case .authorized:
            return Result(id: "microphone", name: name, state: "ok", detail: "Allowed")
        case .notDetermined:
            return Result(id: "microphone", name: name, state: "ask", detail: "Not asked yet",
                          hint: "macOS asks the first time you record, or allow it now.", action: "allow-microphone")
        default:
            return Result(id: "microphone", name: name, state: "problem", detail: "Not allowed",
                          hint: "Turn on Minutely under System Settings → Privacy & Security → Microphone.",
                          action: "microphone-settings")
        }
    }

    /// There's no public way to ask about system-audio recording, so this uses the
    /// private TCC preflight call (as AudioCap does), looked up at run time. If it's
    /// missing, the answer is "unknown" and the no-call-audio warning covers it.
    static func systemAudio() -> Result {
        let name = "System audio"
        let unknown = Result(id: "system-audio", name: name, state: "unknown", detail: "Checked on your first recording",
                             hint: "If the call isn't recorded, Minutely warns you while recording.")
        typealias Preflight = @convention(c) (CFString, CFDictionary?) -> Int
        guard let tcc = dlopen("/System/Library/PrivateFrameworks/TCC.framework/Versions/A/TCC", RTLD_NOW),
              let symbol = dlsym(tcc, "TCCAccessPreflight") else { return unknown }
        let preflight = unsafeBitCast(symbol, to: Preflight.self)
        switch preflight("kTCCServiceAudioCapture" as CFString, nil) {
        case 0:
            return Result(id: "system-audio", name: name, state: "ok", detail: "Allowed")
        case 1:
            return Result(id: "system-audio", name: name, state: "problem", detail: "Not allowed",
                          hint: "Turn on Minutely under System Settings → Privacy & Security → Screen & System Audio Recording (System Audio Recording Only).",
                          action: "audio-settings")
        default:
            return Result(id: "system-audio", name: name, state: "ask", detail: "Not asked yet",
                          hint: "macOS asks the first time you record.")
        }
    }

    /// Optional (milestone 6): Accessibility, to read who's speaking from Teams' window.
    /// Like the microphone, the app's permission covers its sidecar. Asking shows macOS's
    /// prompt and puts Minutely in the list; only the switch there allows it.
    static func teamsNames(ask: Bool) -> Result {
        let name = "Read names from Teams (optional)"
        guard TeamsTiles.enabled else { return Result(id: "teams-names", name: name, state: "unknown", detail: "Turned off") }
        let prompt = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: ask] as CFDictionary
        if AXIsProcessTrustedWithOptions(prompt) {
            return Result(id: "teams-names", name: name, state: "ok", detail: "Allowed")
        }
        return Result(id: "teams-names", name: name, state: "unknown", detail: "Not allowed",
                      hint: "Minutely can note who's speaking from Teams' window while you record. Turn on Minutely under System Settings → Privacy & Security → Accessibility.",
                      action: "allow-accessibility")
    }

    // MARK: transcription

    static func whisper() -> Result {
        guard let url = Transcriber.findWhisperCLI() else {
            return Result(id: "whisper-cli", name: "whisper-cli", state: "problem", detail: "Not installed",
                          hint: "Reinstall Minutely, which includes it. From a terminal build: brew install whisper-cpp")
        }
        let bundled = url.path == Transcriber.bundledWhisperCLI.path
        return Result(id: "whisper-cli", name: "whisper-cli", state: "ok",
                      detail: bundled ? "Bundled with Minutely" : tilde(url.path))
    }

    static func model() -> Result { modelFile(Models.whisper) }

    static func vadModel() -> Result { modelFile(Models.vad) }

    /// Optional (milestone 6): without it, everyone else on the call stays "Others".
    static func voicesModel() -> Result {
        var r = modelFile(Models.voices)
        r.name += " (optional)"
        if r.state == "problem" {
            r.state = "unknown"
            r.detail += ". Without it, everyone else on a call is \"Others\""
        }
        return r
    }

    /// In place and the pinned size (Models.swift). If not, the app offers to
    /// download it (`download-models`); a file set by the env var it leaves alone.
    static func modelFile(_ m: Models.Model) -> Result {
        let path = tilde(m.file.path)
        if m.present { return Result(id: m.id, name: m.name, state: "ok", detail: path) }
        let detail: String
        if let size = m.sizeOnDisk {
            detail = size < 100_000 ? "Too small to be a model (\(size) bytes): \(path)" : "Not the expected file (\(Models.megabytes(size))): \(path)"
        } else {
            detail = "Not downloaded yet"
        }
        if m.overridden {
            return Result(id: m.id, name: m.name, state: "problem", detail: detail, hint: "\(m.env ?? "") points here; fix or unset it.")
        }
        var r = Result(id: m.id, name: m.name, state: "problem", detail: detail,
                       hint: "\(Models.megabytes(m.bytes)) from Hugging Face. In Terminal: notes models --download",
                       action: "download-models")
        r.downloadBytes = m.bytes
        return r
    }

    // MARK: notes

    /// Installed, and logged in (`claude auth status`, which spends no tokens).
    static func claude() -> Result {
        let name = "Claude Code"
        let claude: URL
        do {
            claude = try Notes.findClaude()
        } catch {
            return Result(id: "claude", name: name, state: "problem", detail: "Not installed",
                          hint: "Install Claude Code from https://claude.com/claude-code, then log in with your company account.")
        }
        let login = "In Terminal, run `claude` and log in with your company account (/login)."
        guard let out = try? Notes.run(claude, ["auth", "status", "--json"], cwd: FileManager.default.temporaryDirectory,
                                       stdin: nil, timeout: 20),
              let status = try? JSONSerialization.jsonObject(with: Data(out.stdout.utf8)) as? [String: Any] else {
            return Result(id: "claude", name: name, state: "problem", detail: "Can't tell whether you're logged in (\(tilde(claude.path)))",
                          hint: login)
        }
        guard status["loggedIn"] as? Bool == true else {
            return Result(id: "claude", name: name, state: "problem", detail: "Not logged in", hint: login)
        }
        // The organisation, so you can see it's the company account. Never the email.
        let org = (status["orgName"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let method = status["authMethod"] as? String ?? "unknown"
        var detail = "Logged in"
        if let org { detail += " to \(org)" }
        if method != "claude.ai" { detail += " (\(method))" }
        return Result(id: "claude", name: name, state: "ok", detail: detail)
    }

    /// Optional (milestone 5): Claude's Microsoft 365 connector, which gives meetings
    /// their calendar titles and attendees. Never a problem: without it, everything
    /// else works as before. Asks Claude Code's config, which spends no tokens.
    static func calendar() -> Result {
        let name = "Calendar (optional)"
        let hint = "In claude.ai, open Settings > Connectors and connect Microsoft 365. Minutely then reads your calendar through it."
        guard let claude = try? Notes.findClaude() else {
            return Result(id: "calendar", name: name, state: "unknown", detail: "Needs Claude Code", hint: hint)
        }
        guard let out = try? Notes.run(claude, ["mcp", "get", "claude.ai Microsoft 365"], cwd: FileManager.default.temporaryDirectory,
                                       stdin: nil, timeout: 20) else {
            return Result(id: "calendar", name: name, state: "unknown", detail: "Can't tell whether Microsoft 365 is connected", hint: hint)
        }
        let status = out.stdout.split(separator: "\n").first { $0.contains("Status:") }
            .map { $0.split(separator: ":", maxSplits: 1)[1].trimmingCharacters(in: .whitespaces) }
        if out.status == 0, let status, status.contains("Connected") {
            return Result(id: "calendar", name: name, state: "ok", detail: "Microsoft 365 connected")
        }
        let detail = out.status != 0 ? "Microsoft 365 isn't connected in Claude"
            : "Microsoft 365: \(status.map { $0.drop { !$0.isLetter } }.map(String.init) ?? "not connected")"
        return Result(id: "calendar", name: name, state: "unknown", detail: detail, hint: hint)
    }

    static func notesFolder() -> Result {
        let dir = Notes.notesDir
        let name = "Notes folder"
        let hint = "Choose another folder in Settings, or check that this one's drive is connected."
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        } catch {
            return Result(id: "notes-folder", name: name, state: "problem", detail: "Can't create \(tilde(dir.path))", hint: hint)
        }
        guard FileManager.default.isWritableFile(atPath: dir.path) else {
            return Result(id: "notes-folder", name: name, state: "problem", detail: "Can't write to \(tilde(dir.path))", hint: hint)
        }
        return Result(id: "notes-folder", name: name, state: "ok", detail: tilde(dir.path))
    }

    static func tilde(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
    }
}
