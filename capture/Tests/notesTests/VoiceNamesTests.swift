import Foundation
import Testing
@testable import notes

/// Teams' names on voices (milestone 6, step 4). Every name and time here is made up.
@Suite struct VoiceNamesTests {
    typealias Line = TeamsTiles.Line
    static let priya = "Priya Shah", sam = "Sam Ito", ana = "Ana Ruiz"

    func voices(_ turns: [(String, Double, Double)]) -> Voices {
        Voices(turns: turns.map { (speaker: $0.0, start: $0.1, end: $0.2) }, offset: 0, model: "m", tookSeconds: 1)
    }

    /// Everyone in view from the start to `end`, lit as Teams would for someone talking
    /// at these times: on a little late, off later still.
    func timeline(_ talk: [(String, Double, Double)], inView: [String], end: Double = 1000) -> VoiceNames.Timeline {
        var lines = [Line(t: 0, version: 1), Line(t: 0, readable: true)]
        lines += inView.map { Line(t: 0, tile: $0, speaking: false) }
        var changes: [Line] = []
        for (name, start, stop) in talk {
            changes += [Line(t: start + 0.6, tile: name, speaking: true), Line(t: stop + 1.6, tile: name, speaking: false)]
        }
        lines += changes.sorted { $0.t < $1.t }
        return VoiceNames.Timeline(lines + [Line(t: end, readable: false, why: "stopped")])
    }

    func named(_ v: Voices, _ t: VoiceNames.Timeline?, invited: [String] = []) -> [String?] {
        var v = v
        VoiceNames.apply(&v, timeline: t, invited: invited)
        return v.voices.map(\.name)
    }

    // MARK: the timeline

    @Test func readsStretches() {
        let t = VoiceNames.Timeline([
            Line(t: 0, version: 1), Line(t: 1, readable: true), Line(t: 1, tile: Self.priya, speaking: false),
            Line(t: 3, tile: Self.priya, speaking: true),
            Line(t: 5, readable: false, why: "minimised"), Line(t: 5, gone: Self.priya),
            Line(t: 8, readable: true), Line(t: 8, tile: Self.priya, speaking: true),
            Line(t: 9, tile: Self.priya, speaking: true, muted: false, count: 2), // nothing that matters changed
            Line(t: 10, gone: Self.priya), Line(t: 12, tile: Self.sam, speaking: true), Line(t: 15, readable: false),
        ])
        #expect(t.lit == [.init(name: Self.priya, start: 3, end: 5), .init(name: Self.priya, start: 8, end: 10), .init(name: Self.sam, start: 12, end: 15)])
        #expect(t.seen == [.init(name: Self.priya, start: 1, end: 5), .init(name: Self.priya, start: 8, end: 10), .init(name: Self.sam, start: 12, end: 15)])
        #expect(VoiceNames.Timeline([]).names.isEmpty)
    }

    @Test func aLineCutShortIsSkipped() throws {
        let session = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: session, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: session) }
        #expect(VoiceNames.timeline(session: session) == nil)
        let good = TeamsTiles.encode([Line(t: 0, readable: true), Line(t: 1, tile: Self.priya, speaking: true), Line(t: 4, tile: Self.priya, speaking: false)])
        try (good + Data(#"{"t":5,"ti"#.utf8)).write(to: TeamsTiles.file(session))
        #expect(VoiceNames.timeline(session: session)?.lit == [.init(name: Self.priya, start: 1, end: 4)])
    }

    // MARK: matching

    @Test func aClearMatchNamesTheWholeCall() {
        // Sam is only seen talking once, early on.
        let v = voices([("a", 0, 10), ("b", 10, 20), ("a", 20, 30), ("b", 2000, 2400)])
        let t = timeline([(Self.priya, 0, 10), (Self.sam, 10, 20), (Self.priya, 20, 30)], inView: [Self.priya, Self.sam])
        #expect(named(v, t) == [Self.priya, Self.sam])
    }

    @Test func quickTurnsDontLeakThroughTheLag() {
        // Three seconds each, back to back: the old highlight is still on as the next voice starts.
        var turns: [(String, Double, Double)] = []
        for i in 0..<10 { turns.append((i % 2 == 0 ? Self.priya : Self.sam, Double(i) * 3, Double(i) * 3 + 3)) }
        #expect(named(voices(turns), timeline(turns, inView: [Self.priya, Self.sam])) == [Self.priya, Self.sam])
    }

    @Test func tooLittleGetsNoName() {
        #expect(named(voices([("a", 0, 2.5)]), timeline([(Self.priya, 0, 2.5)], inView: [Self.priya])) == [nil])
        #expect(named(voices([("a", 0, 4)]), timeline([(Self.priya, 0, 4)], inView: [Self.priya])) == [Self.priya])
    }

    @Test func aSplitVoiceGetsItsNameTwice() {
        let talk = [(Self.priya, 0.0, 10.0), (Self.priya, 20, 30), (Self.priya, 40, 50), (Self.priya, 60, 70)]
        let v = voices([("a", 0, 10), ("b", 20, 30), ("a", 40, 50), ("b", 60, 70)])
        #expect(named(v, timeline(talk, inView: [Self.priya])) == [Self.priya, Self.priya])
    }

    // MARK: several people in one voice

    func split(_ v: Voices, _ t: VoiceNames.Timeline) -> [String] {
        var v = v
        VoiceNames.apply(&v, timeline: t, invited: [])
        let once = v
        VoiceNames.apply(&v, timeline: t, invited: [])
        #expect(v == once) // naming them again changes nothing
        return v.voices.map { v in "\(v.id) \(v.name ?? "-") " + v.turns.map { String(Int($0.start)) }.joined(separator: ",") }
    }

    @Test func twoPeopleInOneVoiceAreSplit() {
        let v = voices([("a", 0, 10), ("a", 20, 30), ("a", 40, 50), ("b", 60, 70)])
        let t = timeline([(Self.priya, 0, 10), (Self.sam, 20, 30), (Self.priya, 40, 50), (Self.ana, 60, 70)], inView: [Self.priya, Self.sam, Self.ana])
        #expect(split(v, t) == ["1 \(Self.priya) 0,40", "2 \(Self.ana) 60", "3 \(Self.sam) 20"])
    }

    @Test func whatTeamsDoesntSettleStaysUnnamed() {
        // Nobody is lit at 60, and only Sam is for a moment at 80.
        let v = voices([("a", 0, 10), ("a", 20, 30), ("a", 60, 70), ("a", 80, 88)])
        let t = timeline([(Self.priya, 0, 10), (Self.sam, 20, 30), (Self.sam, 80, 81.5)], inView: [Self.priya, Self.sam])
        #expect(split(v, t) == ["1 - 60,80", "2 \(Self.priya) 0", "3 \(Self.sam) 20"])
    }

    @Test func aTurnBetweenTwoOfTheirsIsTheirs() {
        // "Mm" at 11 is too short to light anything for long.
        let v = voices([("a", 0, 10), ("a", 13, 13.4), ("a", 15, 25), ("a", 40, 50)])
        let t = timeline([(Self.priya, 0, 10), (Self.priya, 15, 25), (Self.sam, 40, 50)], inView: [Self.priya, Self.sam])
        #expect(split(v, t) == ["1 \(Self.priya) 0,13,15", "2 \(Self.sam) 40"])
    }

    @Test func aMomentOfSomeoneElseSplitsNothing() {
        // Two seconds of Sam is too little to be sure of, so nobody gets split off.
        let v = voices([("a", 0, 10), ("a", 20, 22), ("a", 40, 44)])
        let t = timeline([(Self.priya, 0, 4), (Self.sam, 20, 22)], inView: [Self.priya, Self.sam])
        #expect(split(v, t).count == 1)
    }

    @Test func aSplitDoesntCostAnotherVoiceItsName() {
        // Priya's one stretch names voice b. One more on voice a would leave both in doubt.
        let v = voices([("a", 0, 10), ("a", 20, 30), ("a", 40, 50), ("b", 60, 90)])
        let t = timeline([(Self.ana, 0, 10), (Self.sam, 20, 30), (Self.priya, 40, 50), (Self.priya, 60, 90)], inView: [Self.priya, Self.sam, Self.ana])
        #expect(split(v, t) == ["1 - 40", "2 \(Self.priya) 60", "3 \(Self.ana) 0", "4 \(Self.sam) 20"])
    }

    @Test func aVoiceYouNamedIsntSplit() {
        var v = voices([("a", 0, 10), ("a", 20, 30)])
        v.voices[0].name = Self.ana
        v.voices[0].source = .you
        #expect(split(v, timeline([(Self.priya, 0, 10), (Self.sam, 20, 30)], inView: [Self.priya, Self.sam])) == ["1 \(Self.ana) 0,20"])
    }

    @Test func teamsTagsArentPartOfTheName() {
        let t = VoiceNames.Timeline([
            Line(t: 0, readable: true), Line(t: 0, tile: Self.priya, speaking: false),
            Line(t: 1, gone: Self.priya), Line(t: 1, tile: "\(Self.priya) External unfamiliar", speaking: true),
            Line(t: 9, tile: "\(Self.priya) External unfamiliar", speaking: false), Line(t: 20, readable: false),
        ])
        #expect(t.names == [Self.priya])
        #expect(t.lit == [.init(name: Self.priya, start: 1, end: 9)])
    }

    @Test func nothingReadableNamesNobody() {
        let v = voices([("a", 0, 10)])
        #expect(named(v, nil) == [nil])
        #expect(named(v, VoiceNames.Timeline([Line(t: 0, readable: false, why: "no-teams"), Line(t: 20, readable: false, why: "stopped")])) == [nil])
        #expect(named(v, timeline([], inView: [Self.priya])) == [nil])
    }

    @Test func aFrozenTileDoesntCount() {
        // Priya stays lit through a silence, then Sam talks "under" her highlight.
        let silent = voices([("a", 0, 5), ("b", 15, 60)])
        #expect(named(silent, timeline([(Self.priya, 0, 60)], inView: [Self.priya, Self.sam])) == [nil, nil])
        // But not frozen when other tiles still change: she paused, then went on.
        let pause = voices([("a", 0, 5), ("a", 11, 20), ("b", 20, 22)])
        #expect(named(pause, timeline([(Self.priya, 0, 20), (Self.sam, 12, 13)], inView: [Self.priya, Self.sam])) == [Self.priya, nil])
        // No silence, but several voices under one highlight.
        let busy = voices([("a", 0, 20), ("b", 20, 40), ("c", 40, 60)])
        #expect(named(busy, timeline([(Self.priya, 0, 60)], inView: [Self.priya])) == [nil, nil, nil])
        // One voice fills the frozen stretch; Priya's own has several. Only hers gets the name.
        let long = voices([("a", 0, 5), ("a", 10, 15), ("b", 20, 60)])
        #expect(named(long, timeline([(Self.priya, 0, 5), (Self.priya, 10, 15), (Self.priya, 20, 60)], inView: [Self.priya])) == [Self.priya, nil])
    }

    @Test func listenersDontNameAPresenterWhoIsOffScreen() {
        // Ana talks for ten minutes without a tile; Priya's lights up at her "mm"s.
        let nods: [(String, Double, Double)] = (0..<10).map { (i: Int) -> (String, Double, Double) in
            let start = Double(i) * 60
            return (Self.priya, start + 5, start + 6.5)
        }
        #expect(named(voices([("a", 0, 600)]), timeline(nods, inView: [Self.priya])) == [nil])
    }

    @Test func someoneWhoLeftTheScreenKeepsTheirName() {
        // Priya is in view for 20 seconds of an hour, and Sam all along.
        var lines = [Line(t: 0, readable: true), Line(t: 0, tile: Self.priya, speaking: false), Line(t: 0, tile: Self.sam, speaking: false)]
        lines += [Line(t: 1, tile: Self.priya, speaking: true), Line(t: 12, tile: Self.priya, speaking: false), Line(t: 20, gone: Self.priya)]
        let t = VoiceNames.Timeline(lines + [Line(t: 3600, readable: false, why: "stopped")])
        #expect(named(voices([("a", 0, 10.5), ("a", 100, 3500)]), t) == [Self.priya])
    }

    @Test func bothLitAtOnceSaysNothing() {
        let talk = [(Self.priya, 0.0, 20.0), (Self.sam, 0, 20)]
        #expect(named(voices([("a", 0, 20)]), timeline(talk, inView: [Self.priya, Self.sam])) == [nil])
    }

    @Test func aNameYouPickedStays() {
        var v = voices([("a", 0, 10)])
        v.voices[0].name = Self.ana
        v.voices[0].source = .you
        VoiceNames.apply(&v, timeline: timeline([(Self.priya, 0, 10)], inView: [Self.priya]), invited: [])
        #expect(v.voices[0].name == Self.ana && v.voices[0].source == .you)
        #expect(v.voices[0].teams?.first?.name == Self.priya)
    }

    // MARK: spelling and labels

    @Test func spelledAsInvited() {
        let invited = ["Priya Shah", "José Núñez", "Sam Ito"]
        #expect(VoiceNames.spelled("Shah, Priya (Guest)", invited: invited) == "Priya Shah")
        #expect(VoiceNames.spelled("jose nunez", invited: invited) == "José Núñez")
        #expect(VoiceNames.spelled("Priya", invited: invited) == "Priya")
        #expect(VoiceNames.spelled("Meeting Room 4", invited: invited) == "Meeting Room 4")
    }

    @Test func namesThatWouldBreakTheTranscript() {
        #expect(VoiceNames.usable("Sam: sales\nteam") == "Sam sales team")
        for bad in ["Me", "others", "speaker 2", " : ", ""] { #expect(VoiceNames.usable(bad) == nil) }
    }

    @Test func labels() {
        func label(_ v: Voices, _ at: [(Double, Double)]) -> [String] {
            v.label([Segment(start: 0, end: 1, speaker: "Me", text: "x")] + at.map { Segment(start: $0.0, end: $0.1, speaker: "Others", text: "x") }).map(\.speaker)
        }
        var two = voices([("a", 0, 4), ("b", 6, 10)])
        two.voices[0].name = Self.priya
        #expect(label(two, [(0, 4), (6, 9), (50, 51)]) == ["Me", Self.priya, "Speaker 2", "Others"])
        // One person split in two, on their own in the call.
        two.voices[1].name = Self.priya
        two.teamsNames = [Self.priya]
        #expect(label(two, [(0, 4), (6, 9), (50, 51)]) == ["Me", Self.priya, Self.priya, Self.priya])
        // Someone else was there, so a line near no turn could be theirs.
        two.teamsNames = [Self.priya, Self.sam]
        #expect(label(two, [(0, 4), (50, 51)]) == ["Me", Self.priya, "Others"])
    }
}
