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
        /// Something the app can do about it: allow-microphone, microphone-settings, audio-settings.
        var action: String? = nil

        var json: [String: Any] {
            var d: [String: Any] = ["id": id, "name": name, "state": state, "detail": detail]
            if let hint { d["hint"] = hint }
            if let action { d["action"] = action }
            return d
        }
    }

    static func all(askMicrophone: Bool) -> [Result] {
        [microphone(ask: askMicrophone), systemAudio(), whisper(), model(), vadModel(), claude(), notesFolder()]
    }

    static func run(json: Bool, askMicrophone: Bool) {
        let results = all(askMicrophone: askMicrophone)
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

    static func model() -> Result {
        modelFile(id: "whisper-model", name: "Whisper model", url: Paths.model, env: "MINUTELY_MODEL",
                  download: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin")
    }

    static func vadModel() -> Result {
        modelFile(id: "vad-model", name: "Voice detection model", url: Paths.vadModel, env: "MINUTELY_VAD_MODEL",
                  download: "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin")
    }

    /// A model is a file of at least 100 KB; anything smaller is a failed download
    /// (an error page or a Git LFS pointer).
    static func modelFile(id: String, name: String, url: URL, env: String, download: String) -> Result {
        let path = tilde(url.path)
        let overridden = ProcessInfo.processInfo.environment[env] != nil
        let fetch = overridden
            ? "\(env) points here; fix or unset it."
            : "Download it in Terminal: curl -L --create-dirs -o \"\(path.replacingOccurrences(of: "~/", with: "$HOME/"))\" \(download)"
        guard let size = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? Int else {
            return Result(id: id, name: name, state: "problem", detail: "Missing: \(path)", hint: fetch)
        }
        guard size >= 100_000 else {
            return Result(id: id, name: name, state: "problem", detail: "Too small to be a model (\(size) bytes): \(path)",
                          hint: "The download probably failed. " + fetch)
        }
        return Result(id: id, name: name, state: "ok", detail: path)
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
