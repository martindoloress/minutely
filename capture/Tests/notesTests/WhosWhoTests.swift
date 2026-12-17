import Foundation
import Testing
@testable import notes

/// The who's-who panel's cards and picks (milestone 6, step 7). Every name and word here is made up.
@Suite struct WhosWhoTests {
    typealias Pick = WhosWho.Pick

    func voices(_ turns: [(String, Double, Double)]) -> Voices {
        Voices(turns: turns.map { (speaker: $0.0, start: $0.1, end: $0.2) }, offset: 0, model: "m", tookSeconds: 1)
    }

    func others(_ start: Double, _ end: Double, _ text: String = "x") -> Segment {
        Segment(start: start, end: end, speaker: "Others", text: text)
    }

    /// Three voices, 20 s each, and a line for each.
    var three: Voices { voices([("a", 0, 20), ("b", 20, 40), ("c", 40, 60)]) }
    var said: [Segment] { [others(0, 20, "one"), others(20, 40, "two"), others(40, 60, "three")] }

    func picked(_ v: Voices, _ picks: [Pick], people: [String] = []) throws -> Voices {
        var v = v
        try WhosWho.name(&v, picks, people: people)
        return v
    }

    func labels(_ v: Voices) -> [String] { v.label(said).map(\.speaker) }

    // MARK: picks

    @Test func aPickNamesTheVoice() throws {
        let v = try picked(three, [Pick(id: 2, name: " ana  ruiz ")], people: ["Ana Ruiz"])
        #expect(v.voices[1].name == "Ana Ruiz" && v.voices[1].source == .you)
        #expect(labels(v) == ["Speaker 1", "Ana Ruiz", "Speaker 3"])
    }

    @Test func samePersonFollowsTheOther() throws {
        var v = try picked(three, [Pick(id: 3, sameAs: 1)])
        #expect(labels(v) == ["Speaker 1", "Speaker 2", "Speaker 1"])
        v = try picked(v, [Pick(id: 1, name: "Ana Ruiz")])
        #expect(labels(v) == ["Ana Ruiz", "Speaker 2", "Ana Ruiz"])
        // All one person, with no name: as a 1:1 reads.
        #expect(labels(try picked(three, [Pick(id: 2, sameAs: 1), Pick(id: 3, sameAs: 2)])) == ["Others", "Others", "Others"])
    }

    @Test func badPicksAreRefused() {
        for picks in [[Pick(id: 9, name: "Ana")], [Pick(id: 1, sameAs: 9)], [Pick(id: 1, name: "Speaker 2")], [Pick(id: 1, name: "me")],
                      [Pick(id: 1, name: " ")], [Pick(id: 1, sameAs: 1)], [Pick(id: 1, sameAs: 2), Pick(id: 2, sameAs: 1)]] {
            #expect(throws: (any Error).self) { try picked(three, picks) }
        }
    }

    @Test func nothingElseChangesAPick() throws {
        var v = three
        for i in 0..<3 { (v.voices[i].name, v.voices[i].source) = ("Tom Beck", .teams) }
        v = try picked(v, [Pick(id: 1), Pick(id: 2, name: "Ana Ruiz"), Pick(id: 3, sameAs: 2)])
        let before = v
        let lit = VoiceNames.Timeline([.init(t: 0, readable: true), .init(t: 0.5, tile: "Tom Beck", speaking: true), .init(t: 61.5, readable: false)])
        VoiceNames.apply(&v, timeline: lit, invited: [])
        #expect(v.voices.map(\.name) == before.voices.map(\.name) && v.voices.map(\.source) == [.you, .you, .you])
        #expect(labels(v) == ["Speaker 1", "Ana Ruiz", "Ana Ruiz"])
    }

    @Test func aNamePickedForTwoIsYoursOnBoth() throws {
        var v = three
        (v.voices[0].name, v.voices[0].source, v.voices[0].clues) = ("Ana Ruiz", .clues, ["x"])
        v = try picked(v, [Pick(id: 2, name: "ana ruiz")])
        #expect(v.voices[0].source == .you && v.voices[0].clues == nil)
        #expect(labels(v) == ["Ana Ruiz", "Ana Ruiz", "Speaker 3"])
    }

    @Test func readsPicksFromStdin() throws {
        let json = #"{"picks":[{"id":1,"name":"Ana Ruiz"},{"id":2,"sameAs":1},{"id":3,"name":null}]}"#
        #expect(try JSONDecoder().decode(WhosWho.Picks.self, from: Data(json.utf8)).picks == [Pick(id: 1, name: "Ana Ruiz"), Pick(id: 2, sameAs: 1), Pick(id: 3)])
    }

    // MARK: telling them apart again

    @Test func picksMoveToTheSameVoice() throws {
        let old = try picked(three, [Pick(id: 1), Pick(id: 2, name: "Ana Ruiz"), Pick(id: 3, sameAs: 2)])
        // Numbered differently, and a little off.
        var new = voices([("z", 0, 0.5), ("c", 40.5, 60), ("b", 19, 40), ("a", 0.5, 19)])
        new.carryPicks(from: old)
        #expect(new.voices.map { new.label(of: $0) } == ["Speaker 1", "Speaker 2", "Ana Ruiz", "Ana Ruiz"])
        #expect(new.voices.map(\.source) == [nil, .you, .you, .you])
        #expect(new.voices[3].sameAs == 3)
    }

    @Test func aSplitOrJoinedVoiceLosesItsPick() throws {
        let old = try picked(three, [Pick(id: 1, name: "Ana Ruiz"), Pick(id: 2, name: "Tom Beck")])
        var split = voices([("a", 0, 10), ("b", 10, 20), ("c", 20, 40)])
        split.carryPicks(from: old)
        #expect(split.voices.map(\.name) == [nil, nil, "Tom Beck"])
        var joined = voices([("a", 0, 40), ("c", 40, 60)])
        joined.carryPicks(from: old)
        #expect(joined.voices.map(\.name) == [nil, nil])
    }

    @Test func automaticNamesArentCarried() {
        var old = three
        (old.voices[0].name, old.voices[0].source) = ("Ana Ruiz", .teams)
        var new = three
        new.carryPicks(from: old)
        #expect(new == three)
    }

    // MARK: the cards

    @Test func cardsShowTheLongestLines() {
        let v = voices([("a", 0, 100), ("b", 100, 200), ("c", 300, 301)]) // nothing was transcribed for the third
        let lines = [others(0, 5, "short"), others(31, 35, "quite a long one"), others(62, 66, "the longest of them all"),
                     Segment(start: 67, end: 68, speaker: "Me", text: "mine"), others(70, 75, "a longer one"), others(120, 121, "hi")]
        let cards = WhosWho.cards(v, lines, offset: nil)
        #expect(cards.map(\.id) == [1, 2])
        #expect(cards[0].lines.map(\.text) == ["quite a long one", "the longest of them all", "a longer one"])
        #expect(cards[0].lines.map(\.time) == ["00:00:31", "00:01:02", "00:01:10"])
        #expect(cards[0].label == "Speaker 1" && cards[0].seconds == 100 && cards[0].clip == nil)
        #expect(cards[1].lines == [.init(time: "00:02:00", text: "hi")])
    }

    @Test func voicesWithOneNameKeepTheirOwnLines() throws {
        let v = try picked(three, [Pick(id: 1, name: "Ana Ruiz"), Pick(id: 2, name: "Ana Ruiz")])
        #expect(WhosWho.cards(v, said, offset: nil).map { $0.lines.map(\.text) } == [["one"], ["two"], ["three"]])
    }

    @Test func clipsHaveTheVoiceOnItsOwn() {
        let v = voices([("a", 2, 12), ("b", 3, 9), ("a", 20, 22.5)])
        // 9–12 is the longest part of its turns without the other voice. The file starts 2 s in.
        #expect(WhosWho.cards(v, [others(2, 3), others(4, 8)], offset: 2)[0].clip == .init(start: 7, end: 10))
        #expect(WhosWho.clip(voices([("a", 10, 60)]).voices[0], others: [], offset: 0) == .init(start: 10, end: 15))
        #expect(WhosWho.clip(v.voices[1], others: [.init(start: 0, end: 30)], offset: 0) == .init(start: 3, end: 8))
    }

    // MARK: how many are left

    @Test func countsPeopleLeftToName() throws {
        #expect(WhosWho.unnamed(three, said) == 3)
        #expect(WhosWho.unnamed(try picked(three, [Pick(id: 1, name: "Ana Ruiz")]), said) == 2)
        #expect(WhosWho.unnamed(try picked(three, [Pick(id: 1)]), said) == 2)
        #expect(WhosWho.unnamed(try picked(three, [Pick(id: 2, sameAs: 1)]), said) == 2)
        #expect(WhosWho.unnamed(voices([("a", 0, 20), ("b", 20, 29)]), [others(0, 20), others(20, 29)]) == 1) // too short to ask about
        #expect(WhosWho.unnamed(voices([("a", 0, 20)]), [others(0, 20)]) == 0) // a 1:1
    }

    // MARK: the meeting file

    @Test func onlyTheMeetingFilesTranscriptChanges() throws {
        let session = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: session, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: session) }
        let file = session.appendingPathComponent("meeting.md")
        let notes = "---\ndate: x\n---\n\n# Title\n\nAn edit I made.\n"
        try (notes + "\n---\n\n## Transcript\n\n[00:00:01] Speaker 1: hi  \n[00:00:02] Me: yes\n").write(to: file, atomically: true, encoding: .utf8)
        try file.path.write(to: session.appendingPathComponent("meeting-file.txt"), atomically: true, encoding: .utf8)
        try "[00:00:01] Ana Ruiz: hi\n[00:00:02] Me: yes\n".write(to: session.appendingPathComponent("transcript.txt"), atomically: true, encoding: .utf8)
        Notes.updateTranscript(session: session)
        #expect(try String(contentsOf: file, encoding: .utf8) == notes + "\n---\n\n## Transcript\n\n[00:00:01] Ana Ruiz: hi  \n[00:00:02] Me: yes\n")
    }
}
