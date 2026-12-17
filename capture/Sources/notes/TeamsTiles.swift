import ApplicationServices
import AudioToolbox
import Foundation

/// Whose Teams tile is lit up as speaking, and when: a session's `teams.jsonl`
/// (milestone 6). Teams shows each person's name, mute state and highlight to
/// Accessibility, as it does for VoiceOver. This only reads them, never acts on
/// them, so nobody in the call sees anything. Optional: without the permission, or
/// with it turned off, recordings just have no names from Teams.
enum TeamsTiles {
    /// One person's tile as read.
    struct Tile: Equatable {
        var name: String
        var muted: Bool
        /// Teams' highlight is on, whatever the mute state says.
        var lit: Bool
        /// The part of the tile that lights up is there. It isn't while they're muted, or in the
        /// strip Teams shows while you share your screen.
        var highlight: Bool
        /// That part's style names, kept to see what changed if a Teams update breaks this.
        var classes: [String]
    }

    /// One line of teams.jsonl. `t` is seconds from the session's start, like the transcript's times.
    /// `readable` lines say when the highlights can be seen at all; `tile` lines give a
    /// person's whole state each time it changes; `gone` is a tile that went away. While
    /// `readable` is false, nobody's silence means anything.
    struct Line: Codable, Equatable {
        var t: Double
        var version: Int?
        var readable: Bool?
        /// Why not: no-teams, minimised, no-tiles, no-highlight or stopped.
        var why: String?
        var tile: String?
        var speaking: Bool?
        var muted: Bool?
        var highlight: Bool?
        /// Tiles with this name, when there's more than one: perhaps two people.
        var count: Int?
        var classes: String?
        var gone: String?
    }

    static func file(_ session: URL) -> URL { session.appendingPathComponent("teams.jsonl") }

    /// MINUTELY_TEAMS_NAMES=0, else the setting; on unless turned off (and Accessibility is allowed).
    static var enabled: Bool {
        if let env = Settings.value(ProcessInfo.processInfo.environment["MINUTELY_TEAMS_NAMES"]) { return env != "0" }
        return Settings.current.teamsNames ?? true
    }

    // MARK: reading a tile's label

    /// How every other person's tile ends. Your own says "Has context menu" instead.
    static let tileMark = "Context menu is available"
    /// The style name the highlight has while someone talks (found 2026-12-16).
    static let litClass = "vdi-frame-occlusion"
    /// The part that lights up is the tile's only part with this style name. Not its
    /// position: a camera that's off puts another part in front.
    static let partClass = "fui-Flex"

    static func isTile(_ label: String) -> Bool {
        label.contains(tileMark) && !label.hasPrefix("Myself video")
    }

    /// What Teams adds after the name of someone from outside, such as "External unfamiliar"
    /// (seen 2026-12-17). It comes a moment after the tile does, and isn't part of the name.
    private static let tags = [" Unverified", " External", " unfamiliar"]

    /// The name without Teams' tags.
    static func person(_ name: String) -> String {
        var name = name
        while let tag = tags.first(where: { name.hasSuffix($0) }) { name.removeLast(tag.count) }
        return name.trimmingCharacters(in: .whitespaces)
    }

    /// `"<name> Unverified, video is on, muted, Context menu is available"`.
    /// `texts`: the text shown in the tile, which settles names with a comma in them
    /// ("Shah, Priya"). `parts`: the style names of each part of the tile.
    static func parse(label: String, texts: [String], parts: [[String]]) -> Tile? {
        let shown = texts.map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { text in
                guard !text.isEmpty, label.hasPrefix(text) else { return false }
                let rest = label.dropFirst(text.count)
                return rest.contains(",") && person(String(rest.prefix { $0 != "," })).isEmpty
            }
            .max { $0.count < $1.count }
        let full = shown ?? String(label.prefix { $0 != "," })
        let state = label.dropFirst(full.count)
        let name = person(full)
        guard !name.isEmpty, name != tileMark else { return nil }
        let words = state.lowercased().split { !$0.isLetter }
        let light = parts.first { $0.contains(litClass) } ?? parts.first { $0.contains(partClass) }
        return Tile(name: name, muted: words.contains("muted"), lit: light?.contains(litClass) ?? false,
                    highlight: light != nil, classes: (light ?? parts.last ?? []).sorted())
    }

    // MARK: the timeline

    /// Turns readings into teams.jsonl's lines: only what changed.
    struct Timeline {
        private var people: [String: Line] = [:]
        private var readable: Bool?
        private var why: String?
        private(set) var names: Set<String> = []
        private(set) var readableSeconds = 0.0
        private var last: Double?

        /// `blocked`: why there are no tiles, when that's known.
        mutating func update(at time: Double, tiles: [Tile], blocked: String? = nil) -> [Line] {
            let t = (time * 100).rounded() / 100
            if readable == true, let last { readableSeconds += max(0, t - last) }
            last = t
            let why = tiles.isEmpty ? blocked ?? "no-tiles"
                // A muted tile never has the part that lights up, and that's silence, not a blind spot.
                : !tiles.contains(where: \.highlight) && !tiles.allSatisfy(\.muted) ? "no-highlight" : nil
            var lines: [Line] = []
            if readable != (why == nil) || self.why != why {
                readable = why == nil
                self.why = why
                lines.append(Line(t: t, readable: why == nil, why: why))
            }
            var now: [String: Line] = [:]
            for (name, same) in Dictionary(grouping: tiles, by: \.name) {
                // Lit up while muted is a misreading, not speech.
                now[name] = Line(t: 0, tile: name, speaking: same.contains { $0.lit && !$0.muted },
                                 muted: same.allSatisfy(\.muted), highlight: same.contains(where: \.highlight),
                                 count: same.count > 1 ? same.count : nil,
                                 classes: same.map { $0.classes.joined(separator: " ") }.sorted().joined(separator: " | "))
            }
            for name in people.keys.sorted() where now[name] == nil { lines.append(Line(t: t, gone: name)) }
            for (name, line) in now.sorted(by: { $0.key < $1.key }) where people[name] != line {
                var l = line
                l.t = t
                lines.append(l)
            }
            names.formUnion(now.keys)
            people = now
            return lines
        }
    }

    // MARK: reading Teams

    /// Finds the tiles by walking Teams' windows, then re-reads only those.
    final class Reader {
        private var app: AXUIElement?
        private var pid: pid_t = 0
        private var tiles: [(tile: AXUIElement, window: AXUIElement)] = []
        private var minimised = false
        private var lastWalk = -Double.infinity
        private var tilesSeen = -Double.infinity

        /// Between readings: a few times a second in a call, slower without one.
        var pause: Double { tiles.isEmpty ? 1 : 0.25 }

        func read(now: Double) -> (tiles: [Tile], blocked: String?) {
            // Without tiles, back off after a minute: most likely there's no call.
            let every = tiles.isEmpty && now - tilesSeen > 60 ? 5.0 : tiles.isEmpty ? 2 : 3
            if now - lastWalk >= every { walk(now: now) }
            var found = tiles.map { tile($0.tile) }
            // One went away, Teams redrew them, or the window was just minimised.
            if found.contains(where: { $0 == nil }) || tiles.contains(where: { Self.isMinimised($0.window) }) {
                walk(now: now)
                found = tiles.map { tile($0.tile) }
            }
            return (found.compactMap { $0 }, app == nil ? "no-teams" : minimised ? "minimised" : nil)
        }

        private func walk(now: Double) {
            lastWalk = now
            tiles = []
            minimised = false
            if app == nil || kill(pid, 0) != 0 {
                app = nil
                guard let found = Self.teamsPID() else { return }
                pid = found
                app = AXUIElementCreateApplication(found)
                AXUIElementSetMessagingTimeout(app!, 0.5) // a busy Teams mustn't hang this
            }
            for window in Self.attribute(app!, kAXWindowsAttribute) as? [AXUIElement] ?? [] {
                // A minimised window's tiles are frozen: whoever was lit stays lit.
                let found = find(window, depth: 0)
                if found.isEmpty { continue }
                if Self.isMinimised(window) { minimised = true } else { tiles += found.map { ($0, window) } }
            }
            if !tiles.isEmpty { tilesSeen = now }
        }

        private func find(_ e: AXUIElement, depth: Int) -> [AXUIElement] {
            guard depth <= 60 else { return [] }
            if Self.string(e, kAXRoleAttribute) == kAXMenuItemRole, TeamsTiles.isTile(Self.label(e)) {
                return [e]
            }
            return Self.children(e).flatMap { find($0, depth: depth + 1) }
        }

        private func tile(_ e: AXUIElement) -> Tile? {
            let label = Self.label(e)
            guard TeamsTiles.isTile(label) else { return nil }
            let parts = Self.children(e).map { Self.attribute($0, "AXDOMClassList") as? [String] ?? [] }
            return TeamsTiles.parse(label: label, texts: texts(e, label: label), parts: parts)
        }

        /// The texts in a tile, read once per label: they only matter for the name.
        private var textsByLabel: [String: [String]] = [:]
        private func texts(_ e: AXUIElement, label: String) -> [String] {
            if let known = textsByLabel[label] { return known }
            var out: [String] = []
            func collect(_ e: AXUIElement, depth: Int) {
                if Self.string(e, kAXRoleAttribute) == kAXStaticTextRole { out.append(Self.string(e, kAXValueAttribute)) }
                if depth < 6 { for c in Self.children(e) { collect(c, depth: depth + 1) } }
            }
            collect(e, depth: 0)
            if !out.isEmpty { textsByLabel[label] = out }
            return out
        }

        static func isMinimised(_ window: AXUIElement) -> Bool { attribute(window, kAXMinimizedAttribute) as? Bool ?? false }
        static func attribute(_ e: AXUIElement, _ name: String) -> AnyObject? {
            var value: AnyObject?
            return AXUIElementCopyAttributeValue(e, name as CFString, &value) == .success ? value : nil
        }
        static func string(_ e: AXUIElement, _ name: String) -> String { attribute(e, name) as? String ?? "" }
        static func children(_ e: AXUIElement) -> [AXUIElement] { attribute(e, kAXChildrenAttribute) as? [AXUIElement] ?? [] }
        static func label(_ e: AXUIElement) -> String {
            let d = string(e, kAXDescriptionAttribute)
            return d.isEmpty ? string(e, kAXTitleAttribute) : d
        }

        /// Teams itself, not its helpers. From the process list, because NSWorkspace's
        /// only updates on a main run loop, which the recorder doesn't have.
        static func teamsPID() -> pid_t? {
            var pids = [pid_t](repeating: 0, count: Int(proc_listallpids(nil, 0)) + 64)
            let n = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<pid_t>.size))
            return pids.prefix(max(0, Int(n))).first { pid in
                var buf = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
                guard pid > 0, proc_pidpath(pid, &buf, UInt32(buf.count)) > 0 else { return false }
                return String(cString: buf).hasSuffix("/Contents/MacOS/MSTeams")
            }
        }
    }

    // MARK: while recording

    /// Reads the tiles on its own thread, so a slow or stuck Teams never holds up the
    /// audio or stopping. Lines go out as they happen, so a crash loses nothing.
    final class Watcher {
        private let write: ([Line]) -> Void
        private let seconds: () -> Double
        private let lock = NSLock()
        private var stopping = false
        private let done = DispatchSemaphore(value: 0)

        /// `seconds`: the session's clock.
        init(seconds: @escaping () -> Double, write: @escaping ([Line]) -> Void) {
            self.seconds = seconds
            self.write = write
        }

        func start() { Thread.detachNewThread { [self] in run() } }

        /// Waits a moment for the last lines, but never for a stuck Teams.
        func stop() {
            lock.withLock { stopping = true }
            if done.wait(timeout: .now() + 1) == .timedOut { log("teams names: Teams isn't answering, not waiting for it") }
        }

        private var isStopping: Bool { lock.withLock { stopping } }

        private func run() {
            defer { done.signal() }
            // It can be allowed during the call.
            if !AXIsProcessTrusted() {
                log("teams names: Accessibility isn't allowed, so there are no names from Teams")
                while !AXIsProcessTrusted() {
                    for _ in 0..<20 { if isStopping { return }; Thread.sleep(forTimeInterval: 0.25) }
                }
            }
            log("teams names: watching for Teams' tiles")
            let reader = Reader()
            var timeline = Timeline()
            write([Line(t: tidy(seconds()), version: 1)])
            while !isStopping {
                autoreleasepool {
                    let (tiles, blocked) = reader.read(now: seconds())
                    let lines = timeline.update(at: seconds(), tiles: tiles, blocked: blocked)
                    if !lines.isEmpty { write(lines) }
                }
                let until = Date().addingTimeInterval(reader.pause)
                while !isStopping, Date() < until { Thread.sleep(forTimeInterval: 0.125) }
            }
            write([Line(t: tidy(seconds()), readable: false, why: "stopped")])
            // Never names in the log.
            log(String(format: "teams names: %d names seen, highlights readable for %.0fs", timeline.names.count, timeline.readableSeconds))
        }

        private func tidy(_ s: Double) -> Double { (s * 100).rounded() / 100 }
    }

    static func encode(_ lines: [Line]) -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return lines.reduce(into: Data()) { data, line in
            guard let json = try? encoder.encode(line) else { return }
            data.append(json)
            data.append(0x0A)
        }
    }

    /// The recorder's watcher, or nil when it's turned off or the file can't be made.
    static func watcher(session: URL, startHostTime: UInt64) -> Watcher? {
        guard enabled else {
            log("teams names: turned off")
            return nil
        }
        var handle: FileHandle?
        var failed = false
        return Watcher(seconds: {
            Double(Int64(bitPattern: hostNanos(AudioGetCurrentHostTime()) &- hostNanos(startHostTime))) / 1e9
        }) { lines in
            guard !failed else { return }
            do {
                if handle == nil {
                    let url = file(session)
                    try Data().write(to: url)
                    handle = try FileHandle(forWritingTo: url)
                }
                try handle?.write(contentsOf: encode(lines))
            } catch {
                failed = true
                log("teams names: can't write teams.jsonl: \(error.localizedDescription)")
            }
        }
    }

    /// `notes tiles`: prints what a recording would save, without recording.
    static func command() -> Never {
        guard AXIsProcessTrusted() else {
            fail("Accessibility isn't allowed for this terminal (System Settings → Privacy & Security → Accessibility)")
        }
        eprint("Reading Teams' tiles. Ctrl-C stops.\n")
        let start = Date()
        Watcher(seconds: { Date().timeIntervalSince(start) }) { lines in
            fputs(String(decoding: encode(lines), as: UTF8.self), stdout)
            fflush(stdout)
        }.start()
        while true { sleep(60) }
    }
}
