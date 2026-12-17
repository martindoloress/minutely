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
    /// Times the audio stopped coming and the silence written in its place.
    var gaps: Int?
    var gapSeconds: Double?
}

struct SessionMeta: Codable {
    var startedAt: Date
    var stoppedAt: Date?
    var mode: String                 // "teams" or "all"
    var tappedProcesses: [String]    // "pid bundleID" for each tapped process
    var me: TrackMeta?
    var others: TrackMeta?

    /// The session's meta.json, or nil when it's missing or unreadable.
    static func load(_ session: URL) -> SessionMeta? {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return (try? Data(contentsOf: session.appendingPathComponent("meta.json"))).flatMap { try? decoder.decode(SessionMeta.self, from: $0) }
    }
}

enum Paths {
    static let root = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Minutely", isDirectory: true)
    static let sessions = root.appendingPathComponent("sessions", isDirectory: true)
    static let recorderFile = root.appendingPathComponent("recorder.json")
    /// The models, pinned in Models.swift (the env vars override them).
    static var model: URL { Models.whisper.file }
    static var vadModel: URL { Models.vad.file }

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
/// (`started`, `calendar`, `silence`, `audio-back`, `out-of-step`, `auto-stop`, `stopped`) and stops when it reads `stop`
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
    private var warnedMic = false
    /// Tracks already reported as out of step with the clock.
    private var warnedDrift: Set<String> = []
    private var lastMicRestart: UInt64 = 0
    private var stopping = false
    private var autoStopped = false
    /// The calendar lookup (`notes calendar --session`), while it runs.
    private var lookup: Process?
    /// Whose Teams tile is lit up (teams.jsonl).
    private var tiles: TeamsTiles.Watcher?
    /// event.json given by the app (it already knew the meeting), so there's no lookup.
    private var preset: [String: Any]?

    init(session: URL, all: Bool, events: Bool = false, preset: [String: Any]? = nil) {
        self.session = session
        self.all = all
        self.events = events
        self.preset = preset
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
        // -40 dBFS: a quiet room measured about -58 and typing up to about -40,
        // while speech into a laptop mic is around -30 to -20.
        me = try TrackWriter(name: "me", url: session.appendingPathComponent("me.wav"), soundLevel: 0.01,
                             firstChannelOnly: true)
        tap = SystemTap(processes: processes)
        try tap.start(writer: others)
        try mic.start(writer: me)
        try writeJSON(meta, to: session.appendingPathComponent("meta.json"))
        try RecorderInfo(pid: getpid(), session: session.path).save()
        log("recording → \(session.path)")
        tiles = TeamsTiles.watcher(session: session, startHostTime: startHostTime)
        tiles?.start()
        if preset != nil { writePreset() } else { startEventLookup() }
        if events {
            emit(["event": "started", "session": session.path, "pid": Int(getpid()),
                  "mode": meta.mode, "tapped": meta.tappedProcesses, "calendar": lookup != nil || preset != nil])
            if let preset { emit(["event": "calendar", "calendar": preset]) }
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
        startSilenceWatch(stop: stop)
        if !all { watchTeamsProcesses() }
        dispatchMain()
    }

    /// Looks up the meeting in its own process, so recording never waits for it and
    /// stopping doesn't cut it short: event.json is written whenever it ends.
    /// With `events`, its result is passed on as a `calendar` line.
    private func startEventLookup() {
        guard CalendarLookup.useCalendar != false else { return }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: Bundle.main.executablePath ?? CommandLine.arguments[0])
        p.arguments = ["calendar", "--session", session.path, "--at", CalendarLookup.iso(meta.startedAt)]
        p.standardInput = FileHandle.nullDevice
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        p.terminationHandler = { [self] p in
            let status = p.terminationStatus
            DispatchQueue.main.async { self.lookupEnded(status: status) }
        }
        do {
            try p.run()
            try "\(p.processIdentifier)\n".write(to: CalendarLookup.markerFile(session), atomically: true, encoding: .utf8)
            lookup = p
            log("calendar: looking up the meeting")
        } catch {
            log("calendar: can't start the lookup: \(error.localizedDescription)")
        }
    }

    /// Keeps the tap on every Teams process: joining a call starts a new one, and
    /// that's the one playing the call. Core Audio says when its process list changes.
    private func watchTeamsProcesses() {
        var addr = address(kAudioHardwarePropertyProcessObjectList)
        let status = AudioObjectAddPropertyListenerBlock(AudioObjectID.system, &addr, .main) { [self] _, _ in
            guard !stopping, let teams = try? AudioProcess.teams(), !teams.isEmpty else { return }
            let ids = teams.map(\.objectID)
            guard Set(ids) != Set(tap.processes ?? []) else { return }
            do {
                try tap.retap(ids)
                for p in teams where !meta.tappedProcesses.contains("\(p.pid) \(p.bundleID)") {
                    meta.tappedProcesses.append("\(p.pid) \(p.bundleID)")
                }
                log("others: Teams processes changed, now tapping \(ids.count): \(teams.map { "\($0.pid)" }.joined(separator: ", "))")
            } catch {
                log("others: can't tap Teams' new processes: \(error)")
            }
        }
        if status != noErr { log("others: can't watch for new Teams processes (\(status))") }
    }

    /// The app's event.json, written as is but for when the recording started.
    private func writePreset() {
        preset?["at"] = CalendarLookup.iso(meta.startedAt)
        do {
            try CalendarLookup.write(preset ?? [:], to: CalendarLookup.eventFile(session))
            log("calendar: \(preset?["event"] is [String: Any] ? "event" : "no event") given by the app")
        } catch {
            log("calendar: can't write event.json: \(error.localizedDescription)")
        }
    }

    /// Titles and names stay out of the log: only whether an event was found.
    private func lookupEnded(status: Int32) {
        lookup = nil
        try? FileManager.default.removeItem(at: CalendarLookup.markerFile(session))
        guard !stopping else { return }
        let file = CalendarLookup.eventFile(session)
        var document = (try? Data(contentsOf: file)).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        if document == nil {
            log("calendar: the lookup ended (status \(status)) without writing event.json")
            document = CalendarLookup.document(error: "The calendar lookup failed", at: meta.startedAt)
        } else if let error = document?["error"] as? String {
            log("calendar: no event (\(error))")
        } else {
            let found = document?["event"] is [String: Any]
            let choices = (document?["choices"] as? [Any])?.count ?? 0
            let ambiguous = document?["ambiguous"] as? Bool == true
            log("calendar: \(found ? "event found" : ambiguous ? "more than one event is on" : "no event on"), \(choices) to choose from")
        }
        if events, let document { emit(["event": "calendar", "calendar": document]) }
    }

    /// No call audio for this long: warn ("only my mic is being recorded").
    static let silenceWarning: Double = 30
    /// No buffers from the mic for this long: restart it (at most once per `micRetry`).
    static let micStall: Double = 5
    static let micRetry: Double = 15
    /// Still nothing from the mic after this long: warn that you aren't being recorded.
    static let micWarning: Double = 15
    /// A track this many seconds longer or shorter than the time it covers is being
    /// saved at the wrong speed: warn while the meeting can still be saved.
    static let driftWarning: Double = 5
    /// Both tracks quiet for this long: the meeting is over, so stop.
    /// MINUTELY_AUTO_STOP_SECONDS shortens it for testing; 0 turns it off.
    static var autoStopAfter: Double {
        ProcessInfo.processInfo.environment["MINUTELY_AUTO_STOP_SECONDS"].flatMap(Double.init) ?? 600
    }

    private func startSilenceWatch(stop: @escaping () -> Void) {
        let autoStop = Self.autoStopAfter
        var ticks = 0
        let t = DispatchSource.makeTimerSource(queue: .main)
        t.schedule(deadline: .now() + 5, repeating: 5)
        t.setEventHandler { [self] in
            let now = hostNanos(AudioGetCurrentHostTime())
            func quiet(_ track: TrackWriter) -> Double {
                let last = track.lastSoundHostTime != 0 ? track.lastSoundHostTime : startHostTime
                return Double(Int64(bitPattern: now &- hostNanos(last))) / 1e9
            }
            func ago(_ hostTime: UInt64) -> Double {
                Double(Int64(bitPattern: now &- hostNanos(hostTime))) / 1e9
            }
            let othersQuiet = quiet(others)

            // Not quiet but nothing at all: the mic has stopped delivering audio, which
            // happens when the engine misses a change to the input device. Restart it.
            let micStalled = ago(me.lastHostTime != 0 ? me.lastHostTime : startHostTime)
            if micStalled >= Self.micStall, ago(max(lastMicRestart, startHostTime)) >= Self.micRetry {
                lastMicRestart = AudioGetCurrentHostTime()
                mic.restart(reason: "no audio from the mic for \(Int(micStalled))s")
            }
            if micStalled >= Self.micWarning, !warnedMic {
                warnedMic = true
                log("warning: no audio from the mic for \(Int(micStalled))s, so you aren't being recorded")
                if events { emit(["event": "silence", "track": "me", "seconds": Int(micStalled)]) }
            } else if micStalled < Self.micWarning, warnedMic {
                warnedMic = false
                log("me: audio is back")
                if events { emit(["event": "audio-back", "track": "me"]) }
            }

            let meQuiet = quiet(me)
            if othersQuiet >= Self.silenceWarning, !warnedSilent {
                warnedSilent = true
                log("warning: no audio from others for \(Int(othersQuiet))s. Is the call playing through this Mac, and is System Audio Recording allowed (for Minutely, or for your terminal when using the CLI)?")
                if events { emit(["event": "silence", "track": "others", "seconds": Int(othersQuiet)]) }
            } else if othersQuiet < Self.silenceWarning, warnedSilent {
                warnedSilent = false
                log("others: audio is back")
                if events { emit(["event": "audio-back", "track": "others"]) }
            }

            for track in [me!, others!] {
                guard let drift = track.clockDrift, abs(drift) >= Self.driftWarning,
                      warnedDrift.insert(track.name).inserted else { continue }
                log(String(format: "warning: %@ is %.1fs out of step with the clock, so it's being saved at the wrong speed (%@)",
                           track.name, drift, track.sourceFormat))
                if events { emit(["event": "out-of-step", "track": track.name, "seconds": Int(abs(drift))]) }
            }

            // Once a minute, the loudest level on each track, to tune the mic threshold.
            ticks += 1
            if ticks % 12 == 0 {
                func dB(_ level: Float) -> String { level > 0 ? String(format: "%.0f dBFS", 20 * log10(level)) : "silent" }
                log("levels (loudest in the last minute): me \(dB(me.takeLoudest())), others \(dB(others.takeLoudest()))")
            }

            let bothQuiet = min(othersQuiet, meQuiet)
            if autoStop > 0, bothQuiet >= autoStop {
                log("no sound on either track for \(Int(bothQuiet))s: stopping")
                if events { emit(["event": "auto-stop", "seconds": Int(bothQuiet)]) }
                autoStopped = true
                stop()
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
        tiles?.stop() // after the audio is safe
        meta.stoppedAt = Date()
        meta.me = me.meta(sessionStartHostTime: startHostTime)
        meta.others = others.meta(sessionStartHostTime: startHostTime)
        do { try writeJSON(meta, to: session.appendingPathComponent("meta.json")) } catch { log("meta.json: \(error)") }
        // After an auto-stop, `notes stop` should still find this session and
        // transcribe it, so the CLI keeps the recorder info. The app doesn't use it.
        if !(autoStopped && !events) { RecorderInfo.remove() }
        for t in [meta.me, meta.others].compactMap({ $0 }) {
            log(String(format: "%@: %.1fs, offset %.3fs, drift %.3fs, %d errors, %d gaps (%.1fs) filled", t.file,
                       t.durationSeconds, t.startOffsetSeconds ?? .nan, t.clockDriftSeconds ?? .nan, t.errors,
                       t.gaps ?? 0, t.gapSeconds ?? 0))
        }
        if events {
            emit(["event": "stopped", "session": session.path,
                  "me_seconds": tenths(meta.me?.durationSeconds ?? 0), "others_seconds": tenths(meta.others?.durationSeconds ?? 0)])
        }
    }
}
