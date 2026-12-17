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
        /// The voice you said this is the same person as. It has no name of its own then.
        var sameAs: Int?
        /// Whose Teams tile was lit while it talked, named or not: why it has its name, or hasn't.
        var teams: [Evidence]?
        /// The transcript lines that gave it its name, when `clues` did.
        var clues: [String]?
        /// Why it's probably them, when the name is a guess.
        var reason: String?
        /// What's left of a voice that was several people, once Teams' ones were split off.
        /// It may still be more than one, so only you can name it.
        var rest: Bool?
        var seconds: Double { turns.reduce(0) { $0 + $1.end - $1.start } }
    }

    /// Where a name came from. One you picked always wins.
    enum Source: String, Codable {
        case you, teams, clues, guess
        /// Worked out from the transcript, so Teams and you overrule it.
        var fromTranscript: Bool { self == .clues || self == .guess }
    }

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
    /// The same for guesses, with the names the other voices had.
    var guessesFrom: [String]?

    static func file(_ session: URL) -> URL { session.appendingPathComponent("speakers.json") }

    /// The session's, or nil when its voices weren't told apart.
    static func load(_ session: URL) -> Voices? {
        (try? Data(contentsOf: file(session))).flatMap { try? JSONDecoder().decode(Voices.self, from: $0) }
    }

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

    /// The voice that stands for this one's person: itself, unless it's the same person as another.
    func person(_ voice: Voice) -> Voice {
        var v = voice
        for _ in voices { // at most once each, in case they go round in a circle
            guard let next = v.sameAs, let other = voices.first(where: { $0.id == next }) else { break }
            v = other
        }
        return v
    }

    /// What the transcript calls it: its person's name, else `Speaker N`.
    func label(of voice: Voice) -> String {
        let p = person(voice)
        return p.name ?? "Speaker \(p.id)"
    }

    /// What a guess rests on besides the transcript: guessed again only when it changes.
    func guessBasis(_ people: [String]) -> [String] {
        people + voices.filter { $0.source != nil && $0.source != .guess }.map { "\($0.id): \(label(of: $0))" }
    }

    /// Names voices by their label, with what each name rests on.
    mutating func set(_ names: [String: (name: String, source: Source, clues: [String]?, reason: String?)]) {
        for i in voices.indices {
            guard voices[i].rest != true, let n = names["Speaker \(voices[i].id)"] else { continue }
            voices[i].name = n.name
            voices[i].source = n.source
            voices[i].clues = n.clues
            voices[i].reason = n.reason
        }
    }

    mutating func unname(_ i: Int) {
        voices[i].name = nil
        voices[i].source = nil
        voices[i].clues = nil
        voices[i].reason = nil
    }

    mutating func dropGuesses() {
        for i in voices.indices where voices[i].source == .guess { unname(i) }
    }

    /// Puts back the guesses of before, for voices still unnamed and names not taken since.
    mutating func keepGuesses(from old: Voices) {
        let taken = Set(voices.compactMap(\.name))
        for o in old.voices where o.source == .guess && !taken.contains(o.name ?? "") {
            guard let i = voices.firstIndex(where: { $0.id == o.id }), voices[i].name == nil, voices[i].source == nil else { continue }
            voices[i] = o
        }
        guessesFrom = old.guessesFrom
    }

    var picked: Bool { voices.contains { $0.source == .you } }

    /// How much of both voices' talking has to be at the same times for them to be the same voice.
    static let sameVoice = 0.7

    /// Keeps your picks when the voices are told apart again: each goes to the new voice
    /// that talks when the old one did. One that was split or joined since has no clear
    /// match, and its pick is dropped rather than risk a wrong name.
    mutating func carryPicks(from old: Voices) {
        guard old.picked else { return }
        func shared(_ a: Voice, _ b: Voice) -> Double {
            a.turns.reduce(0) { sum, t in b.turns.reduce(sum) { $0 + max(0, min(t.end, $1.end) - max(t.start, $1.start)) } }
        }
        var now: [Int: Int] = [:] // an old voice's id, and where it is in the new ones
        for o in old.voices {
            now[o.id] = voices.indices.first {
                let both = shared(o, voices[$0])
                return both > 0 && both >= Voices.sameVoice * max(o.seconds, voices[$0].seconds)
            }
        }
        for o in old.voices where o.source == .you {
            guard let i = now[o.id] else { continue }
            if o.sameAs != nil {
                guard let other = now[old.person(o).id], other != i else { continue }
                voices[i].sameAs = voices[other].id
            }
            voices[i].name = o.name
            voices[i].source = .you
        }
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
        let names = Dictionary(uniqueKeysWithValues: voices.map { ($0.id, label(of: $0)) })
        let labels = ids.map { $0.flatMap { names[$0] } }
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
    static func voices(session: URL, heard: Bool, onStart: () -> Void = {}) -> Voices? {
        let file = Voices.file(session)
        func none() -> Voices? {
            try? FileManager.default.removeItem(at: file) // an earlier run's, which this transcript may not match
            return nil
        }
        guard heard else { return none() }
        guard enabled else {
            eprint("Not telling voices apart: turned off\n")
            return none()
        }
        guard Models.voices.present else {
            eprint("Not telling voices apart: the model isn't downloaded (notes models --download, or Download in Minutely's Settings)\n")
            return none()
        }
        guard let me = Bundle.main.executableURL else { return none() }
        onStart()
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
            // The audio is the same, so voices you named before still hold.
            if let before = Voices.load(session), before.picked {
                eprint(" failed, so it keeps the voices you named before: \(error.localizedDescription)\n")
                return before
            }
            eprint(" failed, so everyone stays Others: \(error.localizedDescription)\n")
            return none()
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
        let meta = SessionMeta.load(session)

        let started = Date()
        // Never the network: the model is the one Models.swift checked. Not
        // prepareModels, which deletes the folder and downloads it again on a failure.
        ModelHub.offlineMode = true
        let manager = OfflineDiarizerManager()
        manager.initialize(models: try await OfflineDiarizerModels.load(from: Models.folder))
        let result = try await manager.process(wav)
        var voices = Voices(
            turns: result.segments.map { ($0.speakerId, Double($0.startTimeSeconds), Double($0.endTimeSeconds)) },
            offset: meta?.others?.startOffsetSeconds ?? 0, model: model.revision ?? "",
            tookSeconds: tenths(Date().timeIntervalSince(started)))
        if let before = Voices.load(session) {
            // Split as they were before, so picks find their voices.
            if TeamsTiles.enabled, let timeline = VoiceNames.timeline(session: session) { VoiceNames.split(&voices, timeline: timeline) }
            voices.carryPicks(from: before)
        }
        try voices.save(session)
        return voices
    }
}
