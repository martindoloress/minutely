import AVFoundation
import Foundation
import Testing
@testable import notes

/// The waveform (milestone 8, step 2): bars and who talked in each, on made-up lines and audio.
@Suite struct WaveformTests {
    func line(_ speaker: String, _ start: Double, _ end: Double) -> Segment {
        Segment(start: start, end: end, speaker: speaker, text: "x")
    }

    @Test func barsAreAtLeastHalfASecondAndAtMostThreeHundred() {
        #expect(Waveform.barCount(seconds: 10) == 20)
        #expect(Waveform.barCount(seconds: 0.1) == 1)
        #expect(Waveform.barCount(seconds: 42 * 60) == 300)
    }

    @Test func eachBarGoesToWhoeverTalkedMostInIt() {
        let spans: [Waveform.Span] = [
            .init(start: 0, end: 3, who: .me),
            .init(start: 2.5, end: 6, who: .others(voice: 1)),
            .init(start: 8, end: 9, who: .others(voice: 2)),
            .init(start: 8.5, end: 9, who: .me),
        ]
        let who = Waveform.speakers(spans, seconds: 10, count: 5)
        #expect(who == [.me, .others(voice: 1), .others(voice: 1), nil, .others(voice: 2)])
    }

    @Test func aTieGoesToYouThenTheLowerVoice() {
        let tied = Waveform.speakers([.init(start: 0, end: 1, who: .others(voice: 2)), .init(start: 1, end: 2, who: .me)],
                                     seconds: 2, count: 1)
        #expect(tied == [.me])
        let voices = Waveform.speakers([.init(start: 0, end: 1, who: .others(voice: 3)), .init(start: 1, end: 2, who: .others(voice: 1))],
                                       seconds: 2, count: 1)
        #expect(voices == [.others(voice: 1)])
    }

    @Test func othersLinesTakeTheVoiceTheTranscriptPutsThemTo() {
        let voices = Voices(turns: [("A", 0, 5), ("B", 6, 10)], offset: 0, model: "m", tookSeconds: 1)
        let spans = Waveform.spans([line("Me", 0, 1), line("Others", 1, 4), line("Others", 7, 9), line("Others", 20, 21)], voices: voices)
        #expect(spans.map(\.who) == [.me, .others(voice: 1), .others(voice: 2), .others(voice: nil)])
        #expect(Waveform.spans([line("Others", 1, 4)], voices: nil).map(\.who) == [.others(voice: nil)])
    }

    @Test func levelsAreAgainstEachTracksUsualLoudness() {
        // Your mic is much quieter than the call, but both read as full bars.
        let who: [Waveform.Who?] = [.me, .me, .others(voice: 1), nil, .others(voice: 1)]
        let bars = Waveform.bars(speakers: who, loudness: ["me": [0.01, 0.0025, 0.9, 0, 0.5], "others": [0.3, 0, 0.5, 0, 0.5]])
        #expect(bars.map(\.speaker) == ["me", "me", "others", nil, "others"])
        #expect(bars.map(\.voice) == [nil, nil, 1, nil, 1])
        #expect(bars.map(\.level) == [1, 0.5, 1, 0, 1])
    }

    @Test func aQuietLineStillShows() {
        let bars = Waveform.bars(speakers: [.me, .me], loudness: ["me": [1, 0.0001]])
        #expect(bars[1].level == Waveform.minLevel)
        // A track with no audio at all.
        #expect(Waveform.bars(speakers: [.others(voice: nil)], loudness: [:])[0].level == 1)
    }

    @Test func madeFromTheAudioWithTheTracksLinedUp() throws {
        let session = FileManager.default.temporaryDirectory.appendingPathComponent("waveform-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: session, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: session) }
        // 4 s of you, loud for the first 2; the call starts 2 s in, with 2 s of sound.
        try tone(session.appendingPathComponent("me.wav"), [(2, 0.5), (2, 0)])
        try tone(session.appendingPathComponent("others.wav"), [(2, 0.2)])
        let meta = """
            {"startedAt":"2026-12-18T10:00:00Z","mode":"teams","tappedProcesses":[],
             "me":{"file":"me.wav","sourceFormat":"","startOffsetSeconds":0,"durationSeconds":4,"errors":0},
             "others":{"file":"others.wav","sourceFormat":"","startOffsetSeconds":2,"durationSeconds":2,"errors":0}}
            """
        try meta.write(to: session.appendingPathComponent("meta.json"), atomically: true, encoding: .utf8)

        let waveform = try Waveform.make(session: session, segments: [line("Me", 0, 2), line("Others", 2, 4)], voices: nil)
        try waveform.save(session)
        #expect(waveform.seconds == 4)
        #expect(waveform.bars.count == 8)
        #expect(waveform.bars.map(\.speaker) == ["me", "me", "me", "me", "others", "others", "others", "others"])
        #expect(waveform.bars.allSatisfy { $0.level == 1 })
        let saved = try JSONDecoder().decode(Waveform.self, from: Data(contentsOf: Waveform.file(session)))
        #expect(saved == waveform)
    }

    @Test func noAudioNoWaveform() {
        #expect(throws: (any Error).self) {
            try Waveform.make(session: FileManager.default.temporaryDirectory.appendingPathComponent("none-\(UUID().uuidString)"),
                              segments: [line("Me", 0, 1)], voices: nil)
        }
    }

    /// A 16 kHz WAV of a steady square wave: (seconds, amplitude) stretches.
    func tone(_ url: URL, _ parts: [(Double, Float)]) throws {
        let format = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1)!
        let file = try AVAudioFile(forWriting: url, settings: TrackWriter.outFormat.settings, commonFormat: .pcmFormatFloat32, interleaved: false)
        for (seconds, amplitude) in parts {
            let frames = AVAudioFrameCount(seconds * 16_000)
            let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames)!
            buffer.frameLength = frames
            for i in 0..<Int(frames) { buffer.floatChannelData![0][i] = i % 2 == 0 ? amplitude : -amplitude }
            try file.write(from: buffer)
        }
    }
}
