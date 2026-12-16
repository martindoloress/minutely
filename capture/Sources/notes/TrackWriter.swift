import AudioToolbox
import AVFoundation
import Foundation

/// Converts whatever the source gives us (usually 48 kHz float, 1–2 channels)
/// to 16 kHz mono Int16 and appends it to a WAV file. Thread-safe; `write` is
/// called from the capture callback, `finish` once at shutdown.
final class TrackWriter {
    static let outFormat = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000,
                                         channels: 1, interleaved: true)!

    let name: String
    let url: URL
    private var file: AVAudioFile?
    private var converter: AVAudioConverter?
    private let lock = NSLock()

    // Timing, for aligning the two tracks and measuring clock drift.
    private(set) var firstHostTime: UInt64?
    /// Host time of the last buffer: the capture stalls when this stops moving.
    private(set) var lastHostTime: UInt64 = 0
    private var lastBufferSeconds: Double = 0
    /// Audio written so far, the filled gaps included.
    private var audioSeconds: Double = 0
    /// When the next buffer should start if nothing was lost, in host nanoseconds.
    private var expectedNanos: UInt64?
    private(set) var gaps = 0
    private(set) var gapSeconds: Double = 0
    private(set) var sourceFormat = ""
    /// Host time of the last buffer louder than `soundLevel` (for the silence warning and auto-stop).
    private(set) var lastSoundHostTime: UInt64 = 0
    /// RMS level a buffer must reach to count as sound. System audio is digital silence
    /// when nothing plays, so any signal counts; a mic always hears some room noise.
    let soundLevel: Float
    /// Loudest buffer RMS since `takeLoudest()` was last called, for the level log.
    private var loudest: Float = 0
    private(set) var errors = 0
    /// Keep only the first channel instead of mixing them all. For the mic: with voice
    /// processing on, the input can gain channels that carry what the speakers play.
    let firstChannelOnly: Bool

    init(name: String, url: URL, soundLevel: Float = 1e-5, firstChannelOnly: Bool = false) throws {
        self.name = name
        self.url = url
        self.soundLevel = soundLevel
        self.firstChannelOnly = firstChannelOnly
        file = try AVAudioFile(forWriting: url, settings: Self.outFormat.settings,
                               commonFormat: .pcmFormatInt16, interleaved: true)
    }

    func write(_ buffer: AVAudioPCMBuffer, hostTime: UInt64) {
        lock.lock(); defer { lock.unlock() }
        guard let file, buffer.frameLength > 0 else { return }

        if converter == nil || converter!.inputFormat != buffer.format {
            converter = AVAudioConverter(from: buffer.format, to: Self.outFormat)
            if firstChannelOnly, buffer.format.channelCount > 1 {
                converter?.channelMap = [0]
            } else {
                converter?.downmix = true
            }
            sourceFormat = "\(buffer.format)"
        }
        if firstHostTime == nil { firstHostTime = hostTime }
        // Audio stopped coming for a while (the mic restarting, say): write that
        // time as silence, or everything after it would be early against the other track.
        let start = hostNanos(hostTime)
        if let expectedNanos {
            let gap = Double(Int64(bitPattern: start &- expectedNanos)) / 1e9
            if gap >= Self.gapToFill {
                fillSilence(seconds: gap, into: file)
                gaps += 1
                gapSeconds += gap
                audioSeconds += gap
                log(String(format: "%@: no audio for %.1fs, filled with silence", name, gap))
            }
        }
        let seconds = Double(buffer.frameLength) / buffer.format.sampleRate
        lastHostTime = hostTime
        lastBufferSeconds = seconds
        audioSeconds += seconds
        expectedNanos = start + UInt64(seconds * 1e9)
        let level = Self.rms(buffer)
        loudest = max(loudest, level)
        if level > soundLevel { lastSoundHostTime = hostTime }

        let capacity = AVAudioFrameCount(Double(buffer.frameLength) * 16_000 / buffer.format.sampleRate) + 64
        var given = false
        convert(capacity: capacity, into: file) { status in
            if given { status.pointee = .noDataNow; return nil }
            given = true
            status.pointee = .haveData
            return buffer
        }
    }

    /// Shorter breaks are left alone: buffers arrive a little unevenly.
    static let gapToFill: Double = 0.25

    private func fillSilence(seconds: Double, into file: AVAudioFile) {
        var frames = Int(seconds * Self.outFormat.sampleRate)
        let chunk = 16_000
        guard let zeros = AVAudioPCMBuffer(pcmFormat: Self.outFormat, frameCapacity: AVAudioFrameCount(chunk)),
              let samples = zeros.int16ChannelData else { return }
        samples[0].update(repeating: 0, count: chunk)
        while frames > 0 {
            zeros.frameLength = AVAudioFrameCount(min(frames, chunk))
            do { try file.write(from: zeros) } catch {
                errors += 1
                if errors <= 3 { log("\(name): write error \(error)") }
                return
            }
            frames -= chunk
        }
    }

    /// Flushes the resampler and closes the file so the WAV header is final.
    func finish() {
        lock.lock(); defer { lock.unlock() }
        guard let file else { return }
        if converter != nil {
            convert(capacity: 4096, into: file) { status in
                status.pointee = .endOfStream
                return nil
            }
        }
        if #available(macOS 15.0, *) { file.close() }
        self.file = nil
    }

    private func convert(capacity: AVAudioFrameCount, into file: AVAudioFile,
                         input: @escaping (UnsafeMutablePointer<AVAudioConverterInputStatus>) -> AVAudioBuffer?) {
        guard let converter, let out = AVAudioPCMBuffer(pcmFormat: Self.outFormat, frameCapacity: capacity) else { return }
        var error: NSError?
        let status = converter.convert(to: out, error: &error) { _, s in input(s) }
        if status == .error {
            errors += 1
            if errors <= 3 { log("\(name): convert error \(error?.localizedDescription ?? "?")") }
            return
        }
        guard out.frameLength > 0 else { return }
        do { try file.write(from: out) } catch {
            errors += 1
            if errors <= 3 { log("\(name): write error \(error)") }
        }
    }

    /// The loudest buffer level since the last call, and resets it.
    func takeLoudest() -> Float {
        lock.lock(); defer { lock.unlock() }
        defer { loudest = 0 }
        return loudest
    }

    private static func rms(_ buffer: AVAudioPCMBuffer) -> Float {
        guard let ch = buffer.floatChannelData else { return 1 } // non-float: assume sound
        let perChannel = Int(buffer.frameLength) * (buffer.format.isInterleaved ? Int(buffer.format.channelCount) : 1)
        let channels = buffer.format.isInterleaved ? 1 : Int(buffer.format.channelCount)
        guard perChannel > 0 else { return 0 }
        var sum: Float = 0
        for c in 0..<channels {
            let p = ch[c]
            for i in 0..<perChannel { sum += p[i] * p[i] }
        }
        return (sum / Float(perChannel * channels)).squareRoot()
    }

    /// Wall-clock time between the first and last buffer, minus the audio written for
    /// that span. Positive = device clock runs slow. A few ms is normal; seconds mean
    /// the audio is being saved at the wrong speed. nil before the first buffer.
    var clockDrift: Double? {
        lock.lock(); defer { lock.unlock() }
        guard let firstHostTime else { return nil }
        let wall = Double(hostNanos(lastHostTime) - hostNanos(firstHostTime)) / 1e9
        return wall - (audioSeconds - lastBufferSeconds)
    }

    func meta(sessionStartHostTime start: UInt64) -> TrackMeta {
        let offset = firstHostTime.map { Double(Int64(bitPattern: hostNanos($0) &- hostNanos(start))) / 1e9 }
        return TrackMeta(file: url.lastPathComponent, sourceFormat: sourceFormat,
                         startOffsetSeconds: offset,
                         durationSeconds: audioSeconds,
                         clockDriftSeconds: clockDrift, errors: errors,
                         gaps: gaps, gapSeconds: gapSeconds)
    }
}

func hostNanos(_ hostTime: UInt64) -> UInt64 { AudioConvertHostTimeToNanos(hostTime) }

/// Also written to this file when set (the app's recorder logs into the session folder).
var logFile: FileHandle?

func log(_ message: String) {
    let f = DateFormatter()
    f.dateFormat = "HH:mm:ss"
    let line = "[\(f.string(from: Date()))] \(message)\n"
    eprint(line)
    logFile?.seekToEndOfFile()
    logFile?.write(Data(line.utf8))
}

/// Writes to stderr without throwing. `FileHandle.write` raises (and so crashes) once the
/// reader has gone, e.g. the app quit; the recorder must still finish its WAV files then.
func eprint(_ s: String) {
    fputs(s, stderr)
}

/// Prints one JSON object as a line on stdout and flushes it: the machine-readable
/// output of `record --events` and of `--json`. Write errors are ignored, as above.
func emit(_ object: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes]) else { return }
    fputs(String(decoding: data, as: UTF8.self) + "\n", stdout)
    fflush(stdout)
}
