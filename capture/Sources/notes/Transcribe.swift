import Foundation

struct Segment {
    let start: Double   // seconds from session start
    let speaker: String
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
    static func run(session: URL) throws -> String {
        let meta: SessionMeta? = {
            guard let d = try? Data(contentsOf: session.appendingPathComponent("meta.json")) else { return nil }
            let dec = JSONDecoder()
            dec.dateDecodingStrategy = .iso8601
            return try? dec.decode(SessionMeta.self, from: d)
        }()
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

        var segments: [Segment] = []
        for (track, speaker, offset) in [("me", "Me", meta?.me?.startOffsetSeconds),
                                         ("others", "Others", meta?.others?.startOffsetSeconds)] {
            let wav = session.appendingPathComponent("\(track).wav")
            // A WAV with no samples (header only) crashes whisper-cli.
            let size = (try? FileManager.default.attributesOfItem(atPath: wav.path)[.size] as? Int) ?? 0
            guard size > 8192 else {
                eprint("Skipping \(track).wav: no audio recorded\n")
                continue
            }
            let t0 = Date()
            eprint("Transcribing \(track).wav…")
            try whisper(wav: wav, outBase: session.appendingPathComponent(track), log: session.appendingPathComponent("whisper.log"), vad: vad)
            eprint(String(format: " %.1fs\n", Date().timeIntervalSince(t0)))
            let json = try JSONDecoder().decode(WhisperJSON.self, from: Data(contentsOf: session.appendingPathComponent("\(track).json")))
            for item in json.transcription {
                let text = item.text.trimmingCharacters(in: .whitespacesAndNewlines)
                if text.isEmpty || text.hasPrefix("[") && text.hasSuffix("]") { continue } // [BLANK_AUDIO] etc.
                segments.append(Segment(start: Double(item.offsets.from) / 1000 + (offset ?? 0), speaker: speaker, text: text))
            }
        }

        segments.sort { $0.start < $1.start }
        // Join consecutive segments from the same speaker into one line, but start a
        // new line every ~30s so timestamps in the notes can point somewhere useful.
        var lines: [(Double, String, String)] = []
        for s in segments {
            if let last = lines.last, last.1 == s.speaker, s.start - last.0 < 30 {
                lines[lines.count - 1].2 += " " + s.text
            } else {
                lines.append((s.start, s.speaker, s.text))
            }
        }
        let transcript = lines.map { "[\(clock($0.0))] \($0.1): \($0.2)" }.joined(separator: "\n") + "\n"
        try transcript.write(to: session.appendingPathComponent("transcript.txt"), atomically: true, encoding: .utf8)
        return transcript
    }

    private static func whisper(wav: URL, outBase: URL, log: URL, vad: Bool) throws {
        let p = Process()
        p.executableURL = try whisperCLI()
        p.arguments = ["-m", Paths.model.path, "-f", wav.path, "-l", "en", "-oj", "-of", outBase.path, "-np", "-sns"]
            + (vad ? ["--vad", "-vm", Paths.vadModel.path] : [])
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

    private static func clock(_ seconds: Double) -> String {
        let s = max(0, Int(seconds))
        return String(format: "%02d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
    }
}
