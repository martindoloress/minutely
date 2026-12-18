import AVFoundation
import Foundation

/// A meeting's waveform: `waveform.json` (milestone 8). About 300 bars, each with how
/// loud it was and who was talking: you, or a voice on the other side. Worked out
/// once, while the audio is there, and kept after the audio is deleted.
///
/// Who talked comes from the transcript's times (whisper's lines, and for the other
/// side the voice each line is put to), not from the sound, so an echo of the call
/// in your mic doesn't count as you. A voice is kept as its number: the app looks up
/// its name in `speakers.json`, so a name picked later shows without a new waveform.
struct Waveform: Codable, Equatable {
    struct Bar: Codable, Equatable {
        /// 0–1, against how loud that speaker usually is in this meeting.
        var level: Double
        /// `me` or `others`, or nil when nobody was talking.
        var speaker: String?
        /// Which voice on the other side, when they were told apart.
        var voice: Int?
    }

    var version = 1
    /// How long the meeting is.
    var seconds: Double
    var bars: [Bar]

    static let maxBars = 300
    /// The shortest a bar is, so a short recording gets fewer bars rather than slivers.
    static let minBarSeconds = 0.5
    /// The lowest a bar with someone talking is drawn, so a quiet line still shows.
    static let minLevel = 0.12

    static func file(_ session: URL) -> URL { session.appendingPathComponent("waveform.json") }

    /// Who's talking, from when to when.
    enum Who: Equatable, Hashable {
        case me
        case others(voice: Int?)

        var speaker: String {
            if case .me = self { return "me" }
            return "others"
        }

        var voice: Int? {
            if case .others(let v) = self { return v }
            return nil
        }
    }

    struct Span: Equatable {
        var start: Double
        var end: Double
        var who: Who
    }

    static func barCount(seconds: Double) -> Int {
        max(1, min(maxBars, Int((seconds / minBarSeconds).rounded(.up))))
    }

    /// The transcript's lines as spans: `Me` is you, and `Others` the voice it was put to, if any.
    static func spans(_ segments: [Segment], voices: Voices?) -> [Span] {
        segments.compactMap { s in
            switch s.speaker {
            case "Me": return Span(start: s.start, end: s.end, who: .me)
            case "Others": return Span(start: s.start, end: s.end, who: .others(voice: voices?.voice(from: s.start, to: s.end)))
            default: return nil
            }
        }
    }

    /// Who talked most in each of `count` bars over `seconds`, or nil when nobody did.
    static func speakers(_ spans: [Span], seconds: Double, count: Int) -> [Who?] {
        guard seconds > 0, count > 0 else { return [] }
        let width = seconds / Double(count)
        var talk = Array(repeating: [Who: Double](), count: count)
        for s in spans where s.end > s.start {
            let first = max(0, Int(s.start / width))
            let last = min(count - 1, Int(s.end / width))
            guard first <= last else { continue }
            for i in first...last {
                let shared = min(s.end, Double(i + 1) * width) - max(s.start, Double(i) * width)
                if shared > 0 { talk[i][s.who, default: 0] += shared }
            }
        }
        // Ties go to you, then to the lowest voice, so the same files make the same waveform.
        func rank(_ w: Who) -> Int { w == .me ? -1 : w.voice ?? Int.max }
        return talk.map { $0.max { a, b in a.value != b.value ? a.value < b.value : rank(a.key) > rank(b.key) }?.key }
    }

    /// The bars: each speaker's loudness (`loudness[speaker]`, one RMS a bar, from that
    /// speaker's track) against how loud that track usually is when they talk, as
    /// tracks are recorded at very different levels.
    static func bars(speakers: [Who?], loudness: [String: [Double]]) -> [Bar] {
        var usual: [String: Double] = [:]
        for track in ["me", "others"] {
            guard let rms = loudness[track] else { continue }
            let talking = speakers.indices.compactMap { i in speakers[i]?.speaker == track && i < rms.count ? rms[i] : nil }
                .filter { $0 > 0 }.sorted()
            // Near the top rather than the top, so one shout doesn't flatten the rest.
            if !talking.isEmpty { usual[track] = talking[min(talking.count - 1, Int(Double(talking.count) * 0.9))] }
        }
        return speakers.enumerated().map { i, who in
            guard let who else { return Bar(level: 0) }
            var level = 1.0
            if let rms = loudness[who.speaker], i < rms.count, let ref = usual[who.speaker], ref > 0 {
                // A square root, so quieter stretches still read.
                level = max(minLevel, min(1, (rms[i] / ref).squareRoot()))
            } else if loudness[who.speaker] != nil {
                level = minLevel
            }
            return Bar(level: (level * 100).rounded() / 100, speaker: who.speaker, voice: who.voice)
        }
    }

    /// One RMS a bar for a WAV, which starts `offset` seconds into the session.
    static func loudness(wav: URL, offset: Double, seconds: Double, count: Int) throws -> [Double] {
        let file = try AVAudioFile(forReading: wav)
        let rate = file.processingFormat.sampleRate
        let width = seconds / Double(count)
        var squares = Array(repeating: 0.0, count: count)
        var samples = Array(repeating: 0, count: count)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(rate * 10)) else {
            throw Models.error("can't read \(wav.lastPathComponent)")
        }
        var frame = 0
        while file.framePosition < file.length {
            try file.read(into: buffer)
            guard buffer.frameLength > 0, let channel = buffer.floatChannelData?[0] else { break }
            for j in 0..<Int(buffer.frameLength) {
                let bar = Int((offset + Double(frame + j) / rate) / width)
                if bar >= 0, bar < count {
                    let x = Double(channel[j])
                    squares[bar] += x * x
                    samples[bar] += 1
                }
            }
            frame += Int(buffer.frameLength)
        }
        return zip(squares, samples).map { $1 > 0 ? ($0 / Double($1)).squareRoot() : 0 }
    }

    /// Works it out from the session's audio and transcript times. Needs at least one WAV.
    static func make(session: URL, segments: [Segment], voices: Voices?) throws -> Waveform {
        let meta = SessionMeta.load(session)
        var tracks: [(speaker: String, wav: URL, offset: Double, seconds: Double)] = []
        for (speaker, track) in [("me", meta?.me), ("others", meta?.others)] {
            let wav = session.appendingPathComponent("\(speaker).wav")
            guard let file = try? AVAudioFile(forReading: wav), file.length > 0 else { continue }
            tracks.append((speaker, wav, track?.startOffsetSeconds ?? 0, Double(file.length) / file.processingFormat.sampleRate))
        }
        guard !tracks.isEmpty else { throw Models.error("its audio has been deleted, so there's nothing to draw a waveform from") }
        let seconds = max(tracks.map { $0.offset + $0.seconds }.max() ?? 0, segments.map(\.end).max() ?? 0)
        guard seconds > 0 else { throw Models.error("the recording is empty") }
        let count = barCount(seconds: seconds)
        var loudness: [String: [Double]] = [:]
        for t in tracks { loudness[t.speaker] = try Self.loudness(wav: t.wav, offset: t.offset, seconds: seconds, count: count) }
        let who = speakers(spans(segments, voices: voices), seconds: seconds, count: count)
        return Waveform(seconds: (seconds * 10).rounded() / 10, bars: bars(speakers: who, loudness: loudness))
    }

    func save(_ session: URL) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        try encoder.encode(self).write(to: Waveform.file(session), options: .atomic)
    }

    /// For `transcribe`: writes it, or says in the log why not. The transcript doesn't depend on it.
    static func write(session: URL, segments: [Segment], voices: Voices?) {
        do {
            try make(session: session, segments: segments, voices: voices).save(session)
        } catch {
            eprint("No waveform: \(error.localizedDescription)\n")
        }
    }

    /// `notes waveform <session>`: for a meeting transcribed before there were waveforms.
    static func command(_ session: URL, json: Bool) -> Never {
        do {
            let waveform = try make(session: session, segments: try Transcriber.segments(session: session), voices: Voices.load(session))
            try waveform.save(session)
            if json {
                emit(["ok": true, "bars": waveform.bars.count, "seconds": waveform.seconds])
            } else {
                print("Saved \(file(session).path) (\(waveform.bars.count) bars over \(Int(waveform.seconds))s)")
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
