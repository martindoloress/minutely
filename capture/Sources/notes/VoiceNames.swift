import Foundation

/// Puts Teams' names on the voices (milestone 6, step 4): a voice is the person whose
/// tile is lit up while it talks. Once is enough for the whole call. Plain code, and it
/// errs towards no name: a wrong one does more harm than a missing one.
enum VoiceNames {
    // What a name needs. Starting points, until they're checked on real group calls.

    /// Seconds of the voice talking while only that person's tile is lit.
    static let minSeconds = 3.0
    /// The part that is of all the voice's talking while any tile is lit.
    static let minShare = 0.7
    /// The part that is of all the voice's talking while that person's tile is in view.
    /// Someone whose own tile is off screen is never lit, but people saying "mm" to them are.
    static let minCover = 0.25

    /// Teams' highlight comes on about this long after the voice, and goes off about this
    /// long after it (two test calls, 2026-12-16: 0.1–0.9 s and 1.6–1.8 s).
    static let lagOn = 0.5
    static let lagOff = 1.5

    /// A tile lit this long with no voice heard is frozen, not speaking.
    static let maxSilence = 4.0
    /// One voice must do this much of the talking while a tile is lit, or that stretch says
    /// nothing: several voices under one highlight is a frozen window or cross-talk.
    static let minLead = 0.7

    struct Stretch: Equatable {
        var name: String
        var start: Double
        var end: Double
        func overlap(_ from: Double, _ to: Double) -> Double { max(0, min(end, to) - max(start, from)) }
    }

    /// teams.jsonl as stretches of time: whose tile was lit, and whose was in view.
    struct Timeline: Equatable {
        var lit: [Stretch] = []
        var seen: [Stretch] = []
        var names: [String] { Set(seen.map(\.name)).sorted() }

        init(_ lines: [TeamsTiles.Line]) {
            var readable = false
            var speaking: [String: Bool] = [:] // everyone with a tile
            var litSince: [String: Double] = [:], seenSince: [String: Double] = [:]
            for line in lines {
                if let r = line.readable { readable = r }
                if let name = line.tile { speaking[name] = line.speaking ?? false }
                if let name = line.gone { speaking[name] = nil }
                for name in Set(speaking.keys).union(seenSince.keys) {
                    let inView = readable && speaking[name] != nil
                    Self.track(name, inView, line.t, &seenSince, &seen)
                    Self.track(name, inView && speaking[name] == true, line.t, &litSince, &lit)
                }
            }
            // Still open: the recorder died, and the last line is the last thing known.
            for name in seenSince.keys {
                Self.track(name, false, lines.last?.t ?? 0, &seenSince, &seen)
                Self.track(name, false, lines.last?.t ?? 0, &litSince, &lit)
            }
            lit.sort { ($0.start, $0.name) < ($1.start, $1.name) }
            seen.sort { ($0.start, $0.name) < ($1.start, $1.name) }
        }

        private static func track(_ name: String, _ on: Bool, _ t: Double, _ since: inout [String: Double], _ out: inout [Stretch]) {
            if on {
                if since[name] == nil { since[name] = t }
            } else if let start = since.removeValue(forKey: name), t > start {
                out.append(Stretch(name: name, start: start, end: t))
            }
        }
    }

    /// nil without a teams.jsonl. A line cut short by a crash is skipped.
    static func timeline(session: URL) -> Timeline? {
        guard let data = try? Data(contentsOf: TeamsTiles.file(session)) else { return nil }
        let decoder = JSONDecoder()
        return Timeline(data.split(separator: 0x0A).compactMap { try? decoder.decode(TeamsTiles.Line.self, from: $0) })
    }

    // MARK: matching

    /// What Teams' highlights say about each voice, by voice id, strongest first.
    static func evidence(_ voices: [Voices.Voice], _ timeline: Timeline) -> [Int: [Voices.Evidence]] {
        var good: [Stretch] = [], blind: [Stretch] = []
        var stretches: [Int: [String: Int]] = [:]
        for raw in timeline.lit {
            let s = Stretch(name: raw.name, start: raw.start - lagOn, end: raw.end - lagOff)
            guard s.end > s.start else { continue }
            var talk: [(id: Int, seconds: Double)] = []
            var turns: [Voices.Turn] = []
            for v in voices {
                let mine = v.turns.filter { s.overlap($0.start, $0.end) > 0 }
                if mine.isEmpty { continue }
                talk.append((v.id, mine.reduce(0) { $0 + s.overlap($1.start, $1.end) }))
                turns += mine
            }
            let leader = talk.max { $0.seconds < $1.seconds }
            let total = talk.reduce(0) { $0 + $1.seconds }
            if silence(in: s, turns) >= maxSilence || (leader?.seconds ?? 0) < minLead * total {
                blind.append(s)
                continue
            }
            good.append(s)
            if let leader { stretches[leader.id, default: [:]][s.name, default: 0] += 1 }
        }

        // Walks every moment something changes, counting only moments with one voice talking.
        enum What { case voice(Int), lit(String), seen(String), blind }
        var changes: [(t: Double, by: Int, what: What)] = []
        func add(_ start: Double, _ end: Double, _ what: What) { changes += [(start, 1, what), (end, -1, what)] }
        for v in voices { for t in v.turns where t.end > t.start { add(t.start, t.end, .voice(v.id)) } }
        for s in good { add(s.start, s.end, .lit(s.name)) }
        for s in blind { add(s.start, s.end, .blind) }
        for s in timeline.seen { add(s.start, s.end, .seen(s.name)) }
        changes.sort { $0.t < $1.t }

        var talking: [Int: Int] = [:], lit: [String: Int] = [:], seen: [String: Int] = [:], blinds = 0
        var alone: [Int: [String: Double]] = [:], anyLit: [Int: Double] = [:], inView: [Int: [String: Double]] = [:]
        func count<K>(_ d: inout [K: Int], _ k: K, _ by: Int) {
            let n = (d[k] ?? 0) + by
            d[k] = n == 0 ? nil : n
        }
        var last = 0.0
        for c in changes {
            let dt = c.t - last
            if dt > 0, blinds == 0, talking.count == 1, let id = talking.keys.first {
                if !lit.isEmpty { anyLit[id, default: 0] += dt }
                if lit.count == 1, let name = lit.keys.first { alone[id, default: [:]][name, default: 0] += dt }
                for name in seen.keys { inView[id, default: [:]][name, default: 0] += dt }
            }
            last = c.t
            switch c.what {
            case .voice(let id): count(&talking, id, c.by)
            case .lit(let name): count(&lit, name, c.by)
            case .seen(let name): count(&seen, name, c.by)
            case .blind: blinds += c.by
            }
        }

        func round2(_ x: Double) -> Double { (x * 100).rounded() / 100 }
        return alone.reduce(into: [:]) { out, voice in
            let (id, names) = voice
            out[id] = names.map { name, seconds in
                Voices.Evidence(name: name, seconds: round2(seconds), share: round2(seconds / (anyLit[id] ?? seconds)),
                                // The lag lets a highlight reach just outside the time its tile was in view.
                                cover: round2(min(1, seconds / max(inView[id]?[name] ?? 0, seconds))),
                                stretches: stretches[id]?[name] ?? 0)
            }.sorted { ($1.seconds, $0.name) < ($0.seconds, $1.name) }
        }
    }

    /// The longest time in `s` with no voice talking.
    private static func silence(in s: Stretch, _ turns: [Voices.Turn]) -> Double {
        var heard = s.start, longest = 0.0
        for t in turns.sorted(by: { $0.start < $1.start }) {
            longest = max(longest, t.start - heard)
            heard = max(heard, t.end)
        }
        return max(longest, s.end - heard)
    }

    /// The voices Teams names, by id. Two can get one name: one person the diarizer split.
    static func match(_ evidence: [Int: [Voices.Evidence]]) -> [Int: String] {
        var claims: [String: [(id: Int, stretches: Int)]] = [:]
        for (id, all) in evidence {
            guard let e = all.first, e.seconds >= minSeconds, e.share >= minShare, e.cover >= minCover,
                  e.stretches > 0, usable(e.name) != nil else { continue }
            claims[e.name, default: []].append((id, e.stretches))
        }
        var names: [Int: String] = [:]
        for (name, voices) in claims {
            // With several, one stretch isn't enough: someone else talked while a tile was stuck.
            for v in voices where voices.count == 1 || v.stretches > 1 { names[v.id] = name }
        }
        return names
    }

    // MARK: spelling

    /// A name that can label a transcript line, or nil. Guests type their own, so it
    /// mustn't break the `Label: text` format or pass for one of our labels.
    static func usable(_ name: String) -> String? {
        let tidy = name.replacingOccurrences(of: ":", with: " ").split { $0.isWhitespace || $0.isNewline }.joined(separator: " ")
        let label = String(tidy.prefix(80)).trimmingCharacters(in: .whitespaces)
        guard !label.isEmpty, !["me", "others", "unassigned"].contains(label.lowercased()),
              !Notes.isUnnamedVoice(label.capitalized) else { return nil }
        return label
    }

    /// As the invite list spells it, when exactly one invitee has the same words in their
    /// name ("Shah, Priya (Guest)" is Priya Shah). A first name alone isn't enough.
    static func spelled(_ name: String, invited: [String]) -> String {
        let words = self.words(name)
        let same = invited.filter { self.words($0) == words }
        return !words.isEmpty && same.count == 1 ? same[0] : name
    }

    private static func words(_ name: String) -> [String] {
        name.replacing(#/\([^)]*\)/#, with: " ")
            .folding(options: [.caseInsensitive, .diacriticInsensitive], locale: Locale(identifier: "en_US_POSIX"))
            .split { !$0.isLetter && !$0.isNumber }.map(String.init).sorted()
    }

    // MARK: a session

    /// Names `voices` from what Teams showed. A name you picked is never touched. One
    /// from what was said stays unless Teams names that voice, or puts the name on another.
    static func apply(_ voices: inout Voices, timeline: Timeline?, invited: [String]) {
        let found = timeline.map { evidence(voices.voices, $0) } ?? [:]
        let names = match(found)
        voices.teamsNames = timeline?.names
        for i in voices.voices.indices {
            let id = voices.voices[i].id
            voices.voices[i].teams = found[id]
            if voices.voices[i].source == .you { continue }
            let name = names[id].flatMap { usable(spelled($0, invited: invited)) }
            if name == nil, voices.voices[i].source == .clues { continue }
            voices.voices[i].name = name
            voices.voices[i].source = name == nil ? nil : .teams
            voices.voices[i].clues = nil
        }
        let sure = Set(voices.voices.filter { $0.source != .clues }.compactMap(\.name))
        for i in voices.voices.indices where voices.voices[i].source == .clues && sure.contains(voices.voices[i].name ?? "") {
            voices.voices[i].name = nil
            voices.voices[i].source = nil
            voices.voices[i].clues = nil
        }
    }

    /// Names the voices and saves speakers.json. Off means the names already recorded aren't used either.
    static func apply(_ voices: inout Voices, session: URL) {
        CalendarLookup.waitForLookup(session: session) // for the invite list's spelling
        let timeline = TeamsTiles.enabled ? timeline(session: session) : nil
        apply(&voices, timeline: timeline, invited: Notes.meeting(session: session)?.invited ?? [])
        do { try voices.save(session) } catch { eprint("Can't save speakers.json: \(error.localizedDescription)\n") }
        // Never names: this goes in the log.
        eprint(timeline == nil ? "No names from Teams for this session\n"
            : "Named \(voices.voices.filter { $0.name != nil }.count) of \(voices.voices.count) voices, from \(voices.teamsNames?.count ?? 0) people's Teams tiles\n")
    }

    /// `notes names <session>`: names the voices again and rebuilds the transcript from
    /// what whisper and the diarizer already wrote, without the audio.
    static func command(_ session: URL, json: Bool) -> Never {
        do {
            guard let data = try? Data(contentsOf: Voices.file(session)) else {
                throw Models.error("no speakers.json in \(session.path) (notes transcribe makes it)")
            }
            var voices = try JSONDecoder().decode(Voices.self, from: data)
            let segments = try Transcriber.segments(session: session)
            guard !segments.isEmpty else { throw Models.error("no whisper results in \(session.path) (notes transcribe makes them)") }
            apply(&voices, session: session)
            try Transcriber.write(voices.label(segments), session: session)
            if json {
                emit(["ok": true, "voices": voices.voices.count, "named": voices.voices.filter { $0.name != nil }.count])
            } else {
                for v in voices.voices {
                    print(String(format: "Speaker %d: %.0fs, %@", v.id, v.seconds, v.name ?? "no name"))
                    for e in v.teams ?? [] {
                        print(String(format: "    %@: lit for %.1fs of it in %d stretches, %.0f%% of its lit time, %.0f%% of its time with them in view",
                                     e.name, e.seconds, e.stretches, e.share * 100, e.cover * 100))
                    }
                }
            }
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
