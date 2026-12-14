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
    private(set) var lastHostTime: UInt64 = 0
    private(set) var lastBufferFrames: Int64 = 0
    private(set) var sourceFrames: Int64 = 0
    private(set) var sourceRate: Double = 0
    private(set) var sourceFormat = ""
    /// Host time of the last buffer louder than `soundLevel` (for the silence warning and auto-stop).
    private(set) var lastSoundHostTime: UInt64 = 0
    /// RMS level a buffer must reach to count as sound. System audio is digital silence
    /// when nothing plays, so any signal counts; a mic always hears some room noise.
    let soundLevel: Float
    /// Loudest buffer RMS since `takeLoudest()` was last called, for the level log.
    private var loudest: Float = 0
    private(set) var errors = 0

    init(name: String, url: URL, soundLevel: Float = 1e-5) throws {
        self.name = name
        self.url = url
        self.soundLevel = soundLevel
        file = try AVAudioFile(forWriting: url, settings: Self.outFormat.settings,
                               commonFormat: .pcmFormatInt16, interleaved: true)
    }

    func write(_ buffer: AVAudioPCMBuffer, hostTime: UInt64) {
        lock.lock(); defer { lock.unlock() }
        guard let file, buffer.frameLength > 0 else { return }

        if converter == nil || converter!.inputFormat != buffer.format {
            converter = AVAudioConverter(from: buffer.format, to: Self.outFormat)
            converter?.downmix = true
            sourceRate = buffer.format.sampleRate
            sourceFormat = "\(buffer.format)"
        }
        if firstHostTime == nil { firstHostTime = hostTime }
        lastHostTime = hostTime
        lastBufferFrames = Int64(buffer.frameLength)
        sourceFrames += Int64(buffer.frameLength)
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

    func meta(sessionStartHostTime start: UInt64) -> TrackMeta {
        let first = firstHostTime.map(hostNanos)
        let last = hostNanos(lastHostTime)
        var offset: Double?
        var drift: Double?
        if let first {
            offset = Double(Int64(bitPattern: first &- hostNanos(start))) / 1e9
            if sourceRate > 0 {
                // Wall-clock time between the first and last buffer, minus the audio
                // the device delivered in that span. Positive = device clock runs slow.
                let wall = Double(last - first) / 1e9
                let audio = Double(sourceFrames - lastBufferFrames) / sourceRate
                drift = wall - audio
            }
        }
        return TrackMeta(file: url.lastPathComponent, sourceFormat: sourceFormat,
                         startOffsetSeconds: offset,
                         durationSeconds: sourceRate > 0 ? Double(sourceFrames) / sourceRate : 0,
                         clockDriftSeconds: drift, errors: errors)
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
