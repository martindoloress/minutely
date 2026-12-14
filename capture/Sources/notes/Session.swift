import AudioToolbox
import Foundation

struct TrackMeta: Codable {
    var file: String
    var sourceFormat: String
    /// Seconds from the session start to this track's first sample. Added to
    /// whisper's segment times so the two tracks line up.
    var startOffsetSeconds: Double?
    var durationSeconds: Double
    /// Wall clock minus delivered audio over the whole recording (measured, not corrected).
    var clockDriftSeconds: Double?
    var errors: Int
}

struct SessionMeta: Codable {
    var startedAt: Date
    var stoppedAt: Date?
    var mode: String                 // "teams" or "all"
    var tappedProcesses: [String]    // "pid bundleID" for each tapped process
    var me: TrackMeta?
    var others: TrackMeta?
}

enum Paths {
    static let root = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Minutely", isDirectory: true)
    static let sessions = root.appendingPathComponent("sessions", isDirectory: true)
    static let recorderFile = root.appendingPathComponent("recorder.json")
    static var model: URL {
        if let p = ProcessInfo.processInfo.environment["MINUTELY_MODEL"] { return URL(fileURLWithPath: p) }
        return root.appendingPathComponent("models/ggml-large-v3-turbo.bin")
    }
    /// Silero voice activity detection model. Without it Whisper invents stock
    /// phrases ("I'm going to go ahead and get started.") over silent stretches.
    static var vadModel: URL {
        if let p = ProcessInfo.processInfo.environment["MINUTELY_VAD_MODEL"] { return URL(fileURLWithPath: p) }
        return root.appendingPathComponent("models/ggml-silero-v5.1.2.bin")
    }

    static func newSession() throws -> URL {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd_HHmmss"
        let dir = sessions.appendingPathComponent(f.string(from: Date()), isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
}

/// Written once both captures are running; removed on clean shutdown.
struct RecorderInfo: Codable {
    var pid: Int32
    var session: String

    static func load() -> RecorderInfo? {
        guard let d = try? Data(contentsOf: Paths.recorderFile) else { return nil }
        return try? JSONDecoder().decode(RecorderInfo.self, from: d)
    }
    func save() throws { try JSONEncoder().encode(self).write(to: Paths.recorderFile, options: .atomic) }
    static func remove() { try? FileManager.default.removeItem(at: Paths.recorderFile) }
}

func writeJSON<T: Encodable>(_ value: T, to url: URL) throws {
    let e = JSONEncoder()
    e.outputFormatting = [.prettyPrinted, .sortedKeys]
    e.dateEncodingStrategy = .iso8601
    try e.encode(value).write(to: url, options: .atomic)
}

/// The recorder process: runs both captures until SIGINT/SIGTERM, then
/// finalises the WAV files and meta.json. `onStop` runs after that.
///
/// With `events` (the app's sidecar mode) it also prints JSON lines on stdout
/// (`started`, `silence`, `audio-back`, `stopped`) and stops when it reads `stop`
/// on stdin or stdin closes, so the app never has to kill it.
final class Recorder {
    let session: URL
    let all: Bool
    let events: Bool
    private let startHostTime = AudioGetCurrentHostTime()
    private var meta: SessionMeta
    private var tap: SystemTap!
    private let mic = MicCapture()
    private var me: TrackWriter!
    private var others: TrackWriter!
    private var sources: [DispatchSourceSignal] = []
    private var silenceTimer: DispatchSourceTimer?
    private var warnedSilent = false
    private var stopping = false

    init(session: URL, all: Bool, events: Bool = false) {
        self.session = session
        self.all = all
        self.events = events
        meta = SessionMeta(startedAt: Date(), mode: all ? "all" : "teams", tappedProcesses: [])
    }

    func run(onStop: @escaping () -> Void) throws -> Never {
        try MicCapture.ensurePermission()

        var processes: [AudioObjectID]?
        if !all {
            let teams = try AudioProcess.teams()
            guard !teams.isEmpty else {
                throw NSError(domain: "notes", code: 2, userInfo: [NSLocalizedDescriptionKey:
                    "no Teams audio processes found. Is Teams running? Use --all to record every app instead."])
            }
            processes = teams.map(\.objectID)
            meta.tappedProcesses = teams.map { "\($0.pid) \($0.bundleID)" }
            log("others: tapping \(teams.count) Teams processes: \(teams.map { "\($0.pid)" }.joined(separator: ", "))")
        } else {
            log("others: global tap (all apps)")
        }

        others = try TrackWriter(name: "others", url: session.appendingPathComponent("others.wav"))
        me = try TrackWriter(name: "me", url: session.appendingPathComponent("me.wav"))
        tap = SystemTap(processes: processes)
        try tap.start(writer: others)
        try mic.start(writer: me)
        try writeJSON(meta, to: session.appendingPathComponent("meta.json"))
        try RecorderInfo(pid: getpid(), session: session.path).save()
        log("recording → \(session.path)")
        if events {
            emit(["event": "started", "session": session.path, "pid": Int(getpid()),
                  "mode": meta.mode, "tapped": meta.tappedProcesses])
        }

        let stop = { [self] in
            guard !stopping else { return }
            stopping = true
            shutdown()
            onStop()
            exit(0)
        }
        for sig in [SIGINT, SIGTERM] {
            signal(sig, SIG_IGN)
            let src = DispatchSource.makeSignalSource(signal: sig, queue: .main)
            src.setEventHandler(handler: stop)
            src.resume()
            sources.append(src)
        }
        if events {
            // Stop on a `stop` line or when stdin closes (the app quit or crashed).
            Thread.detachNewThread {
                while let line = readLine() {
                    if line.trimmingCharacters(in: .whitespaces) == "stop" { break }
                }
                DispatchQueue.main.async(execute: stop)
            }
        }
        startSilenceWatch()
        dispatchMain()
    }

    private func startSilenceWatch() {
        let t = DispatchSource.makeTimerSource(queue: .main)
        t.schedule(deadline: .now() + 5, repeating: 5)
        t.setEventHandler { [self] in
            let now = hostNanos(AudioGetCurrentHostTime())
            let last = others.lastSoundHostTime != 0 ? others.lastSoundHostTime : startHostTime
            let silent = Double(now - hostNanos(last)) / 1e9
            if silent >= 30, !warnedSilent {
                warnedSilent = true
                log("warning: no audio from others for \(Int(silent))s. Is the call playing through this Mac, and is System Audio Recording allowed (for Minutely, or for your terminal when using the CLI)?")
                if events { emit(["event": "silence", "track": "others", "seconds": Int(silent)]) }
            } else if silent < 30, warnedSilent {
                warnedSilent = false
                log("others: audio is back")
                if events { emit(["event": "audio-back", "track": "others"]) }
            }
        }
        t.resume()
        silenceTimer = t
    }

    private func shutdown() {
        log("stopping…")
        silenceTimer?.cancel()
        mic.stop()
        tap.stop()
        me.finish()
        others.finish()
        meta.stoppedAt = Date()
        meta.me = me.meta(sessionStartHostTime: startHostTime)
        meta.others = others.meta(sessionStartHostTime: startHostTime)
        do { try writeJSON(meta, to: session.appendingPathComponent("meta.json")) } catch { log("meta.json: \(error)") }
        RecorderInfo.remove()
        for t in [meta.me, meta.others].compactMap({ $0 }) {
            log(String(format: "%@: %.1fs, offset %.3fs, drift %.3fs, %d errors", t.file, t.durationSeconds,
                       t.startOffsetSeconds ?? .nan, t.clockDriftSeconds ?? .nan, t.errors))
        }
        if events {
            emit(["event": "stopped", "session": session.path,
                  "me_seconds": tenths(meta.me?.durationSeconds ?? 0), "others_seconds": tenths(meta.others?.durationSeconds ?? 0)])
        }
    }
}
