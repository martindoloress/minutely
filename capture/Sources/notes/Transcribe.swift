import Foundation

struct Segment {
    let start: Double   // seconds from session start
    let end: Double
    var speaker: String
    let text: String
}

private struct WhisperJSON: Decodable {
    struct Item: Decodable {
        struct Offsets: Decodable { let from: Int; let to: Int }
        let offsets: Offsets
        let text: String
    }
    let transcription: [Item]
}

enum Transcriber {
    /// The copy bundled next to this executable (the app's sidecar), else
    /// whisper-cli on PATH, else Homebrew's folders (a GUI app doesn't get the shell's PATH).
    static func findWhisperCLI() -> URL? {
        let candidates = [bundledWhisperCLI.path] + (ProcessInfo.processInfo.environment["PATH"] ?? "")
            .split(separator: ":").map { "\($0)/whisper-cli" } + ["/opt/homebrew/bin/whisper-cli", "/usr/local/bin/whisper-cli"]
        return candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) }).map { URL(fileURLWithPath: $0) }
    }

    /// Where the app bundles whisper-cli: in Contents/MacOS, next to `notes`.
    static var bundledWhisperCLI: URL {
        let me = (Bundle.main.executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0])).resolvingSymlinksInPath()
        return me.deletingLastPathComponent().appendingPathComponent("whisper-cli")
    }

    static func whisperCLI() throws -> URL {
        guard let url = findWhisperCLI() else {
            throw NSError(domain: "notes", code: 3, userInfo: [NSLocalizedDescriptionKey: "whisper-cli not found (reinstall Minutely, or brew install whisper-cpp)"])
        }
        return url
    }

    /// Transcribes me.wav and others.wav, merges them by time and writes transcript.txt.
    /// `onVoices` is called when it goes on to telling the voices apart.
    static func run(session: URL, onVoices: () -> Void = {}) throws -> String {
        guard FileManager.default.fileExists(atPath: Paths.model.path) else {
            throw NSError(domain: "notes", code: 4, userInfo: [NSLocalizedDescriptionKey: "model not found at \(Paths.model.path) (notes models --download, or Download in Minutely's Settings)"])
        }

        let vad = FileManager.default.fileExists(atPath: Paths.vadModel.path)
        if !vad {
            eprint("""
                No VAD model at \(Paths.vadModel.path), so silent stretches may get made-up lines.
                Get it: notes models --download (or Download in Minutely's Settings)

                """)
        }

        for track in ["me", "others"] {
            let wav = session.appendingPathComponent("\(track).wav")
            // A WAV with no samples (header only) crashes whisper-cli.
            let size = (try? FileManager.default.attributesOfItem(atPath: wav.path)[.size] as? Int) ?? 0
            guard size > 8192 else {
                eprint("Skipping \(track).wav: no audio recorded\n")
                continue
            }
            let t0 = Date()
            eprint("Transcribing \(track).wav…")
            func transcribe(context: Bool) throws -> WhisperJSON {
                try whisper(wav: wav, outBase: session.appendingPathComponent(track), log: session.appendingPathComponent("whisper.log"),
                            vad: vad, context: context)
                return try JSONDecoder().decode(WhisperJSON.self, from: Data(contentsOf: results(session, track)))
            }
            var json = try transcribe(context: true)
            // Not always without context: it gives fewer, longer segments, so it's
            // less clear who spoke when.
            if loops(json.transcription.map(\.text)) {
                eprint(" it got stuck repeating itself, so again without context…")
                json = try transcribe(context: false)
            }
            eprint(String(format: " %.1fs\n", Date().timeIntervalSince(t0)))
        }

        var segments = try segments(session: session)
        let heard = segments
        var named: Voices?
        if var voices = Diarizer.voices(session: session, heard: segments.contains { $0.speaker == "Others" }, onStart: onVoices) {
            VoiceNames.apply(&voices, session: session)
            segments = voices.label(segments)
            named = voices
        }
        let transcript = try write(segments, session: session)
        Waveform.write(session: session, segments: heard, voices: named)
        return transcript
    }

    /// Whisper's results for a track: `me.json` or `others.json`.
    private static func results(_ session: URL, _ track: String) -> URL { session.appendingPathComponent("\(track).json") }

    /// Both tracks' lines as whisper wrote them, in session time, as `Me` and `Others`.
    static func segments(session: URL) throws -> [Segment] {
        let meta = SessionMeta.load(session)
        var segments: [Segment] = []
        for (track, speaker, offset) in [("me", "Me", meta?.me?.startOffsetSeconds ?? 0),
                                         ("others", "Others", meta?.others?.startOffsetSeconds ?? 0)] {
            let file = results(session, track)
            guard FileManager.default.fileExists(atPath: file.path) else { continue }
            for item in try JSONDecoder().decode(WhisperJSON.self, from: Data(contentsOf: file)).transcription {
                let text = item.text.trimmingCharacters(in: .whitespacesAndNewlines)
                if text.isEmpty || text.hasPrefix("[") && text.hasSuffix("]") { continue } // [BLANK_AUDIO] etc.
                segments.append(Segment(start: Double(item.offsets.from) / 1000 + offset, end: Double(item.offsets.to) / 1000 + offset,
                                        speaker: speaker, text: text))
            }
        }
        return segments
    }

    @discardableResult
    static func write(_ segments: [Segment], session: URL) throws -> String {
        let transcript = lines(segments)
        try transcript.write(to: session.appendingPathComponent("transcript.txt"), atomically: true, encoding: .utf8)
        return transcript
    }

    /// The transcript: `[hh:mm:ss] Label: text` lines, by time.
    static func lines(_ segments: [Segment]) -> String {
        joined(segments).map { "[\(clock($0.start))] \($0.speaker): \($0.text)" }.joined(separator: "\n") + "\n"
    }

    static func joined(_ segments: [Segment]) -> [(start: Double, speaker: String, text: String)] {
        // Join consecutive segments from the same speaker into one line, but start a
        // new line every ~30s so timestamps in the notes can point somewhere useful.
        var lines: [(start: Double, speaker: String, text: String)] = []
        for s in segments.sorted(by: { $0.start < $1.start }) {
            if let last = lines.last, last.speaker == s.speaker, s.start - last.start < 30 {
                lines[lines.count - 1].text += " " + s.text
            } else {
                lines.append((s.start, s.speaker, s.text))
            }
        }
        return lines
    }

    /// Whether whisper got stuck: the same one or two sentences, four or more times in
    /// a row. On poor audio it can feed on its own last words for minutes, making up
    /// text over real speech. Short ones ("Yeah.") do repeat in real calls.
    static func loops(_ texts: [String]) -> Bool {
        let texts = texts.map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
        for period in 1...2 {
            var same = 0
            for i in texts.indices.dropFirst(period) {
                same = texts[i] == texts[i - period] && texts[i].count > 12 ? same + 1 : 0
                if same >= 3 * period { return true }
            }
        }
        return false
    }

    /// `context`: whether whisper reads on from the text before (its default).
    private static func whisper(wav: URL, outBase: URL, log: URL, vad: Bool, context: Bool) throws {
        let p = Process()
        p.executableURL = try whisperCLI()
        p.arguments = ["-m", Paths.model.path, "-f", wav.path, "-l", "en", "-oj", "-of", outBase.path, "-np", "-sns"]
            + (vad ? ["--vad", "-vm", Paths.vadModel.path] : []) + (context ? [] : ["-mc", "0"])
        if !FileManager.default.fileExists(atPath: log.path) { FileManager.default.createFile(atPath: log.path, contents: nil) }
        let h = try FileHandle(forWritingTo: log)
        h.seekToEndOfFile()
        // whisper-cli prints every transcribed line on stdout: keep that out of the log,
        // which is meant to be safe to send. The results are in the -oj JSON.
        p.standardOutput = FileHandle.nullDevice
        p.standardError = h
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0 else {
            throw NSError(domain: "notes", code: 5, userInfo: [NSLocalizedDescriptionKey:
                "whisper-cli failed on \(wav.lastPathComponent) (exit \(p.terminationStatus)); see \(log.path)"])
        }
    }

    static func clock(_ seconds: Double) -> String {
        let s = max(0, Int(seconds))
        return String(format: "%02d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
    }
}
