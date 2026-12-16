import Foundation
import Testing
@testable import notes

/// Voices on lines (milestone 6, step 2), on made-up turns.
@Suite struct VoicesTests {
    func voices(_ turns: [(String, Double, Double)], offset: Double = 0) -> Voices {
        Voices(turns: turns.map { (speaker: $0.0, start: $0.1, end: $0.2) }, offset: offset, model: "m", tookSeconds: 1)
    }

    func others(_ start: Double, _ end: Double, _ text: String = "x") -> Segment {
        Segment(start: start, end: end, speaker: "Others", text: text)
    }

    @Test func numbersVoicesByFirstSpeechInSessionTime() {
        let v = voices([("S9", 20, 25), ("S2", 3, 10), ("S9", 30, 31), ("S4", 5, 5)], offset: 1.5)
        #expect(v.voices.map(\.id) == [1, 2])
        #expect(v.voices[0].turns == [.init(start: 4.5, end: 11.5)])
        #expect(v.voices[1].turns == [.init(start: 21.5, end: 26.5), .init(start: 31.5, end: 32.5)])
    }

    @Test func mostOverlapWins() {
        let v = voices([("a", 0, 4), ("b", 4, 10), ("a", 10, 11)])
        #expect(v.voice(from: 2, to: 9) == 2)
        #expect(v.voice(from: 0, to: 6) == 1)
        // Two short turns of one voice count together.
        #expect(voices([("a", 0, 2), ("b", 2, 5), ("a", 5, 7)]).voice(from: 0, to: 7) == 1)
    }

    @Test func noOverlapTakesTheNearestWithinASecond() {
        let v = voices([("a", 0, 4), ("b", 6, 10)])
        #expect(v.voice(from: 4.2, to: 4.6) == 1)
        #expect(v.voice(from: 5.2, to: 5.6) == 2)
        #expect(v.voice(from: 12, to: 13) == nil)
        #expect(voices([]).voice(from: 0, to: 1) == nil)
    }

    @Test func labelsOnlyOthers() {
        let v = voices([("a", 0, 4), ("b", 6, 10)])
        let me = Segment(start: 1, end: 3, speaker: "Me", text: "x")
        #expect(v.label([others(0, 4), me, others(6, 9), others(50, 51)]).map(\.speaker) == ["Speaker 1", "Me", "Speaker 2", "Others"])
    }

    @Test func oneVoiceStaysOthers() {
        #expect(voices([("a", 0, 4)]).label([others(0, 4), others(50, 51)]).map(\.speaker) == ["Others", "Others"])
        // A second voice nothing was transcribed for doesn't count.
        #expect(voices([("a", 0, 4), ("b", 30, 31)]).label([others(0, 4)]).map(\.speaker) == ["Others"])
    }

    @Test func aNewVoiceStartsANewLine() {
        var segments = [others(0, 2, "one"), others(2, 4, "two"), others(4, 6, "three"), others(40, 41, "four")]
        for (i, s) in ["Speaker 1", "Speaker 1", "Speaker 2", "Speaker 2"].enumerated() { segments[i].speaker = s }
        #expect(Transcriber.lines(segments.reversed()) == """
            [00:00:00] Speaker 1: one two
            [00:00:04] Speaker 2: three
            [00:00:40] Speaker 2: four

            """)
    }

    @Test func spotsWhisperRepeatingItself() {
        let a = " We'll send it over on Friday.", b = " That sounds good to me."
        #expect(Transcriber.loops(["Hello there everyone."] + Array(repeating: a, count: 4)))
        #expect(Transcriber.loops([a, b, a, b, a, b, a, b]))
        #expect(!Transcriber.loops([a, a, a, b]))
        #expect(!Transcriber.loops([a, b, a, b, a]))
        #expect(!Transcriber.loops(Array(repeating: " Yeah.", count: 9)))
        #expect(!Transcriber.loops([]))
    }

    @Test func modelsArePinned() {
        #expect(Models.all.last?.id == "voices-model") // optional, so it can't hold up the others
        #expect(Models.all.filter(\.optional).map(\.id) == ["voices-model"])
        #expect(Models.voices.files.count == 21)
        for f in Models.all.flatMap(\.files) {
            #expect(f.sha256.count == 64)
            #expect(f.url.absoluteString.contains(#/\/resolve\/[0-9a-f]{40}\//#))
        }
    }
}
