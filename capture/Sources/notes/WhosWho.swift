import Foundation

/// The who's-who panel's side of the CLI (milestone 6, step 7): `notes voices` gives
/// the app a card for each voice, and `notes name` saves who you say they are.
enum WhosWho {
    /// An unnamed voice heard for less than this isn't worth asking about.
    static let minSeconds = 10.0
    static let clipSeconds = 5.0

    // MARK: the cards

    struct Card: Encodable, Equatable {
        struct Line: Encodable, Equatable {
            var time: String
            var text: String
        }
        /// Where to find the voice on its own in others.wav, in seconds from the file's start.
        struct Clip: Encodable, Equatable {
            var start: Double
            var end: Double
        }
        var id: Int
        var name: String?
        var source: Voices.Source?
        var sameAs: Int?
        /// Why it's probably them, when the name is a guess.
        var reason: String?
        /// What the transcript calls it.
        var label: String
        var seconds: Double
        /// Its longest lines, in the order they were said.
        var lines: [Line]
        var clip: Clip?
    }

    /// One card for each voice with words in the transcript. `offset`: when others.wav
    /// starts in the session, or nil once it's gone.
    static func cards(_ voices: Voices, _ segments: [Segment], offset: Double?) -> [Card] {
        let labelled = voices.label(segments)
        var labels: [Int: String] = [:]
        // Lines by voice rather than by label: two voices can share a name.
        var byVoice = segments
        for (i, s) in segments.enumerated() where s.speaker == "Others" {
            guard let id = voices.voice(from: s.start, to: s.end) else { continue }
            byVoice[i].speaker = String(id)
            labels[id] = labelled[i].speaker
        }
        let said = Dictionary(grouping: Transcriber.joined(byVoice), by: \.speaker)
        return voices.voices.compactMap { v in
            guard let label = labels[v.id], let lines = said[String(v.id)] else { return nil }
            let longest = lines.sorted { $0.text.count > $1.text.count }.prefix(3).sorted { $0.start < $1.start }
            let others = voices.voices.filter { $0.id != v.id }.flatMap(\.turns)
            return Card(id: v.id, name: v.name, source: v.source, sameAs: v.sameAs, reason: v.reason, label: label, seconds: tenths(v.seconds),
                        lines: longest.map { Card.Line(time: Transcriber.clock($0.start), text: $0.text) },
                        clip: offset.flatMap { clip(v, others: others, offset: $0) })
        }
    }

    /// The start of the longest stretch with only this voice talking.
    static func clip(_ voice: Voices.Voice, others: [Voices.Turn], offset: Double) -> Card.Clip? {
        var best: (start: Double, end: Double)?
        func consider(_ start: Double, _ end: Double) {
            if end > start, end - start > (best.map { $0.end - $0.start } ?? 0) { best = (start, end) }
        }
        let others = others.sorted { $0.start < $1.start }
        for t in voice.turns {
            var from = t.start
            for o in others where o.start < t.end && o.end > t.start {
                consider(from, min(o.start, t.end))
                from = max(from, o.end)
            }
            consider(from, t.end)
        }
        if best == nil { for t in voice.turns { consider(t.start, t.end) } } // never alone
        return best.map {
            let start = max(0, $0.start - offset)
            return Card.Clip(start: start, end: min($0.end - offset, start + clipSeconds))
        }
    }

    /// How many people are left to name: `Speaker N` in the transcript, heard for long
    /// enough, and not one you've said isn't known. A 1:1's one voice is `Others`, so never.
    static func unnamed(_ voices: Voices, _ segments: [Segment]) -> Int {
        let labels = Set(voices.label(segments).map(\.speaker))
        return Dictionary(grouping: voices.voices) { voices.person($0).id }.filter { id, all in
            guard let person = voices.voices.first(where: { $0.id == id }) else { return false }
            return person.name == nil && person.source != .you && labels.contains(voices.label(of: person))
                && all.reduce(0) { $0 + $1.seconds } >= minSeconds
        }.count
    }

    /// Voices whose name is a guess you haven't confirmed.
    static func guessed(_ voices: Voices, _ segments: [Segment]) -> Int {
        let labels = Set(voices.label(segments).map(\.speaker))
        return voices.voices.filter { $0.source == .guess && labels.contains(voices.label(of: $0)) }.count
    }

    static func guessed(session: URL) -> Int {
        guard let voices = Voices.load(session), let segments = try? Transcriber.segments(session: session) else { return 0 }
        return guessed(voices, segments)
    }

    /// For a session; 0 when its voices weren't told apart.
    static func unnamed(session: URL) -> Int {
        guard let voices = Voices.load(session), let segments = try? Transcriber.segments(session: session) else { return 0 }
        return unnamed(voices, segments)
    }

    // MARK: your picks

    /// Who one voice is. With neither a name nor `sameAs`, it's "Not known".
    struct Pick: Decodable, Equatable {
        var id: Int
        var name: String?
        var sameAs: Int?
    }

    struct Picks: Decodable { var picks: [Pick] }

    /// Puts your picks on the voices. `people` are the names to spell them like. Voices
    /// given a name another one has are one person: the panel asks before it sends that.
    static func name(_ voices: inout Voices, _ picks: [Pick], people: [String]) throws {
        for pick in picks {
            guard let i = voices.voices.firstIndex(where: { $0.id == pick.id }) else { throw NotesError("there's no voice \(pick.id) in this meeting") }
            var name: String?
            if let said = pick.name {
                let known = voices.voices.filter { $0.id != pick.id }.compactMap(\.name)
                let spellings = (people + known).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
                name = VoiceNames.usable(VoiceNames.spelled(said, invited: spellings))
                guard name != nil else { throw NotesError("\"\(said)\" can't be used as a name") }
            } else if let other = pick.sameAs, !voices.voices.contains(where: { $0.id == other }) {
                throw NotesError("there's no voice \(other) in this meeting")
            }
            voices.voices[i].name = name
            voices.voices[i].sameAs = name == nil ? pick.sameAs : nil
            voices.voices[i].source = .you
            voices.voices[i].clues = nil
            voices.voices[i].reason = nil
        }
        // Following "same person as" from any voice has to end at one that isn't.
        guard voices.voices.allSatisfy({ voices.person($0).sameAs == nil }) else {
            throw NotesError("those voices are each the same person as the other: pick who one of them is")
        }
        // You've said these are the same person, so the name is yours on both.
        let picked = Set(voices.voices.filter { $0.source == .you }.compactMap(\.name))
        for i in voices.voices.indices where voices.voices[i].name.map(picked.contains) == true {
            voices.voices[i].source = .you
            voices.voices[i].clues = nil
            voices.voices[i].reason = nil
        }
    }

    // MARK: the commands

    private static func load(_ session: URL) throws -> (Voices, [Segment]) {
        guard let voices = Voices.load(session) else { throw NotesError("no speakers.json in \(session.path) (notes transcribe makes it)") }
        let segments = try Transcriber.segments(session: session)
        guard !segments.isEmpty else { throw NotesError("no whisper results in \(session.path) (notes transcribe makes them)") }
        return (voices, segments)
    }

    private static func people(_ session: URL, _ voices: Voices) -> [String] {
        VoiceClues.people(invited: Notes.meeting(session: session)?.invited ?? [], teams: voices.teamsNames ?? [])
    }

    /// `notes voices <session>`
    static func voicesCommand(_ session: URL, json: Bool) -> Never {
        run(json: json) {
            let (voices, segments) = try load(session)
            let wav = session.appendingPathComponent("others.wav")
            let size = (try? FileManager.default.attributesOfItem(atPath: wav.path)[.size] as? Int) ?? 0
            let offset = size > 8192 ? SessionMeta.load(session)?.others?.startOffsetSeconds ?? 0 : nil
            let cards = cards(voices, segments, offset: offset)
            if json {
                let list = try JSONSerialization.jsonObject(with: JSONEncoder().encode(cards))
                emit(["ok": true, "voices": list, "people": people(session, voices), "unnamed": unnamed(voices, segments),
                      "guessed": guessed(voices, segments)])
                return
            }
            for c in cards {
                print(String(format: "Speaker %d: %@, %.0fs", c.id, c.sameAs.map { "same person as Speaker \($0)" } ?? c.name ?? "no name", c.seconds)
                    + (c.source.map { " (\($0.rawValue))" } ?? ""))
                for l in c.lines { print("    [\(l.time)] \(l.text)") }
            }
        }
    }

    /// `notes name <session>`: picks as JSON on stdin, `{"picks": [{"id": 1, "name": "Ana Ruiz"}]}`.
    static func nameCommand(_ session: URL, json: Bool) -> Never {
        run(json: json) {
            var (voices, segments) = try load(session)
            let input = FileHandle.standardInput.readDataToEndOfFile()
            guard let picks = try? JSONDecoder().decode(Picks.self, from: input).picks else {
                throw NotesError(#"the picks on stdin aren't {"picks": [{"id": 1, "name": "…"}]}"#)
            }
            try name(&voices, picks, people: people(session, voices))
            try voices.save(session)
            try Transcriber.write(voices.label(segments), session: session)
            Notes.updateTranscript(session: session)
            if json {
                emit(["ok": true, "unnamed": unnamed(voices, segments)])
            } else {
                print("Saved. \(unnamed(voices, segments)) left to name")
            }
        }
    }

    private static func run(json: Bool, _ body: () throws -> Void) -> Never {
        do {
            try body()
            exit(0)
        } catch {
            if json {
                emit(["ok": false, "error": error.localizedDescription])
                exit(1)
            }
            fail(error.localizedDescription)
        }
    }
}
