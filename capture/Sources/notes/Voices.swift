import FluidAudio
import Foundation

/// Who spoke when on the Others track: a session's `speakers.json` (milestone 6).
/// Voices are numbered in order of first speech. Names and times only: nothing in
/// here identifies a voice by its sound.
struct Voices: Codable, Equatable {
    struct Turn: Codable, Equatable {
        /// Seconds from the session's start, like the transcript's times.
        var start: Double
        var end: Double
    }

    struct Voice: Codable, Equatable {
        var id: Int
        var turns: [Turn]
        /// Who it is, when known, and who says so.
        var name: String?
        var source: Source?
        /// Whose Teams tile was lit while it talked, named or not: why it has its name, or hasn't.
        var teams: [Evidence]?
        /// The transcript lines that gave it its name, when `clues` did.
        var clues: [String]?
        var seconds: Double { turns.reduce(0) { $0 + $1.end - $1.start } }
    }

    /// Where a name came from. One you picked always wins.
    enum Source: String, Codable { case you, teams, clues }

    /// One person's Teams highlight against one voice. See VoiceNames for the limits.
    struct Evidence: Codable, Equatable {
        var name: String
        /// The voice talking while only this tile was lit.
        var seconds: Double
        /// That, out of its talking while any tile was lit.
        var share: Double
        /// That, out of its talking while this tile was in view.
        var cover: Double
        /// Times this tile was lit with this voice doing the talking.
        var stretches: Int
    }

    var version = 1
    /// The model's commit.
    var model: String
    /// How long telling them apart took.
    var tookSeconds: Double
    var voices: [Voice]
    /// Everyone whose Teams tile was seen, or nil without a timeline.
    var teamsNames: [String]?
    /// The people Claude was told of when it last looked for clues, or nil if it hasn't.
    /// Asked again only when they change.
    var cluesFrom: [String]?

    static func file(_ session: URL) -> URL { session.appendingPathComponent("speakers.json") }

    /// From the diarizer's turns (its own speaker ids, times from the WAV's start).
    /// `offset`: when the WAV starts in the session.
    init(turns: [(speaker: String, start: Double, end: Double)], offset: Double, model: String, tookSeconds: Double) {
        self.model = model
        self.tookSeconds = tookSeconds
        voices = []
        var index: [String: Int] = [:]
        func ms(_ s: Double) -> Double { (s * 1000).rounded() / 1000 }
        for t in turns.sorted(by: { $0.start < $1.start }) where t.end > t.start {
            let i = index[t.speaker] ?? voices.count
            if i == voices.count {
                index[t.speaker] = i
                voices.append(Voice(id: i + 1, turns: []))
            }
            voices[i].turns.append(Turn(start: ms(t.start + offset), end: ms(t.end + offset)))
        }
    }

    /// How far from a turn a line can be and still be that voice's: short replies
    /// ("Yeah") often fall just outside one.
    static let nearest = 1.0

    /// The voice talking most during start–end, else the one whose turn is nearest
    /// within a second, else nil.
    func voice(from start: Double, to end: Double) -> Int? {
        var best: (id: Int, overlap: Double)?
        var near: (id: Int, gap: Double)?
        for v in voices {
            var overlap = 0.0
            for t in v.turns {
                let shared = min(end, t.end) - max(start, t.start)
                if shared > 0 {
                    overlap += shared
                } else if -shared <= Voices.nearest, -shared < near?.gap ?? .infinity {
                    near = (v.id, -shared)
                }
            }
            if overlap > best?.overlap ?? 0 { best = (v.id, overlap) }
        }
        return best?.id ?? near?.id
    }

    func save(_ session: URL) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(self).write(to: Voices.file(session), options: .atomic)
    }

    /// Puts each Others line to its voice: its name, else `Speaker N`. When only one
    /// voice has lines and it has no name they all stay `Others`, so a 1:1 reads as
    /// it always has. Two voices with one name are one person.
    func label(_ segments: [Segment]) -> [Segment] {
        let ids = segments.map { $0.speaker == "Others" ? voice(from: $0.start, to: $0.end) : nil }
        let names = Dictionary(uniqueKeysWithValues: voices.map { ($0.id, $0.name) })
        let labels = ids.map { id in id.map { names[$0].flatMap { $0 } ?? "Speaker \($0)" } }
        let heard = Set(labels.compactMap { $0 })
        // The only voice, and the only person Teams showed: lines near no turn are theirs too.
        var rest: String?
        if heard.count == 1, let only = heard.first {
            guard voices.contains(where: { $0.name == only }) else { return segments }
            if teamsNames?.count == 1 { rest = only }
        }
        return zip(segments, labels).map { segment, label in
            var s = segment
            if s.speaker == "Others", let label = label ?? rest { s.speaker = label }
            return s
        }
    }
}

/// Tells the voices on `others.wav` apart with FluidAudio, offline. Optional: when
/// it's off, has no model, or goes wrong, the transcript has `Others` as before.
enum Diarizer {
    /// MINUTELY_DIARIZE=0, else the setting; on unless turned off.
    static var enabled: Bool {
        if let env = Settings.value(ProcessInfo.processInfo.environment["MINUTELY_DIARIZE"]) { return env != "0" }
        return Settings.current.diarize ?? true
    }

    /// For `transcribe`: the session's voices, or nil (the log says why). It runs as
    /// its own process (`notes diarize`), so a crash inside Core ML (a known one on
    /// macOS 14) or a hang can't cost the transcript.
    static func voices(session: URL, heard: Bool) -> Voices? {
        let file = Voices.file(session)
        try? FileManager.default.removeItem(at: file) // an earlier run's, which this transcript may not match
        guard heard else { return nil }
        guard enabled else {
            eprint("Not telling voices apart: turned off\n")
            return nil
        }
        guard Models.voices.present else {
            eprint("Not telling voices apart: the model isn't downloaded (notes models --download, or Download in Minutely's Settings)\n")
            return nil
        }
        guard let me = Bundle.main.executableURL else { return nil }
        eprint("Telling voices apart…")
        do {
            let wav = session.appendingPathComponent("others.wav")
            let bytes = (try FileManager.default.attributesOfItem(atPath: wav.path)[.size] as? Int) ?? 0
            // It takes seconds; this is for a hang. 16 kHz, 16-bit mono is 32,000 bytes a second.
            let out = try Notes.run(me, ["diarize", session.path, "--json"], cwd: session, stdin: nil,
                                    timeout: 120 + Double(bytes) / 32_000 / 20, name: "Telling voices apart")
            guard out.status == 0 else {
                let last = out.stdout.split(separator: "\n").last.map(String.init) ?? ""
                let result = (try? JSONSerialization.jsonObject(with: Data(last.utf8))) as? [String: Any]
                throw Models.error(result?["error"] as? String ?? "it stopped with status \(out.status)")
            }
            let voices = try JSONDecoder().decode(Voices.self, from: Data(contentsOf: file))
            eprint(String(format: " %d heard, %.1fs\n", voices.voices.count, voices.tookSeconds))
            return voices
        } catch {
            try? FileManager.default.removeItem(at: file)
            eprint(" failed, so everyone stays Others: \(error.localizedDescription)\n")
            return nil
        }
    }

    /// `notes diarize <session>`: writes speakers.json.
    static func command(_ session: URL, json: Bool) -> Never {
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result: Result<Voices, Error>?
        Task.detached {
            do { result = .success(try await run(session)) } catch { result = .failure(error) }
            done.signal()
        }
        done.wait()
        switch result! {
        case .success(let voices):
            if json {
                emit(["ok": true, "voices": voices.voices.count, "seconds": voices.tookSeconds])
            } else {
                for v in voices.voices { print(String(format: "Speaker %d: %.0fs in %d turns", v.id, v.seconds, v.turns.count)) }
                print("Saved \(Voices.file(session).path) (\(voices.tookSeconds)s)")
            }
            exit(0)
        case .failure(let error):
            if json {
                emit(["ok": false, "error": error.localizedDescription])
                exit(1)
            }
            fail(error.localizedDescription)
        }
    }

    private static func run(_ session: URL) async throws -> Voices {
        let model = Models.voices
        guard model.present else {
            throw Models.error("the speaker separation model isn't downloaded (notes models --download)")
        }
        let wav = session.appendingPathComponent("others.wav")
        guard FileManager.default.fileExists(atPath: wav.path) else { throw Models.error("no others.wav in \(session.path)") }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let meta = (try? Data(contentsOf: session.appendingPathComponent("meta.json"))).flatMap { try? decoder.decode(SessionMeta.self, from: $0) }

        let started = Date()
        // Never the network: the model is the one Models.swift checked. Not
        // prepareModels, which deletes the folder and downloads it again on a failure.
        ModelHub.offlineMode = true
        let manager = OfflineDiarizerManager()
        manager.initialize(models: try await OfflineDiarizerModels.load(from: Models.folder))
        let result = try await manager.process(wav)
        let voices = Voices(
            turns: result.segments.map { ($0.speakerId, Double($0.startTimeSeconds), Double($0.endTimeSeconds)) },
            offset: meta?.others?.startOffsetSeconds ?? 0, model: model.revision ?? "",
            tookSeconds: tenths(Date().timeIntervalSince(started)))
        try voices.save(session)
        return voices
    }
}
