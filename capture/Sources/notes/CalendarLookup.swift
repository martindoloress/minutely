import Foundation

/// Milestone 5: the user's calendar events, read through Claude's Microsoft 365
/// connector. Claude only fetches: it runs `outlook_calendar_search` and copies
/// fixed fields into JSON. This code checks every field, turns the times into
/// dates and picks the meeting, so a bad reply means "no calendar", never a guess.
///
/// What the connector returns (checked 2026-12-15, docs/milestone-5.md step 0):
/// - With a date range and `order`, each event's start and end are a wall-clock
///   `dateTime` ("2026-12-15T09:30:00.0000000") in the mailbox's Windows time zone
///   ("AUS Eastern Standard Time"). Its free-text search path returns UTC with a
///   trailing Z and most fields null instead, so the prompt always asks for a range.
/// - There's no Teams flag: Teams invites have `location` "Microsoft Teams Meeting"
///   and a teams.microsoft.com link in the (truncated) `summary`.
/// - You're among the attendees when invited, but not when you're the organizer.
enum CalendarLookup {
    /// What an event without a title is called, as in Outlook. Never the notes' title.
    static let untitled = "(no title)"

    struct Person: Codable, Equatable {
        var name: String
        var address: String
    }

    struct Event: Codable, Equatable {
        var title: String
        var start: Date
        var end: Date
        var organizer: Person?
        /// Everyone invited apart from you, the organizer included. Not who joined.
        var attendees: [Person]
        var teams: Bool
        var allDay: Bool
        var cancelled: Bool
        var declined: Bool

        /// Why this event can't be the meeting being recorded, if it can't.
        var skipReason: String? {
            if cancelled { return "cancelled" }
            if declined { return "declined" }
            if allDay { return "all day" }
            return nil
        }
    }

    struct Lookup {
        var events: [Event]
        var seconds: Double = 0
        var costUSD: Double?
    }

    struct Pick: Equatable {
        /// The event picked, or nil: nothing on, or `ambiguous`.
        var index: Int?
        /// The events that could be on, likeliest first: the scratchpad's Change list.
        var candidates: [Int]
        /// Two equally likely events: the scratchpad asks instead.
        var ambiguous: Bool
    }

    static let tools = [
        "mcp__claude_ai_Microsoft_365__outlook_calendar_search",
        "mcp__claude_ai_Microsoft_365__get_me",
    ]

    /// How long to wait for Claude. Past it the meeting just has no event.
    static var timeout: TimeInterval {
        ProcessInfo.processInfo.environment["MINUTELY_CALENDAR_TIMEOUT"].flatMap(TimeInterval.init) ?? 60
    }

    // MARK: picking

    /// An event this long is a block of the day (a whole-day event that isn't marked
    /// all day, working hours), not a meeting: it's never picked by itself, only offered.
    static let longest: TimeInterval = 12 * 3600

    /// Events that are on at `now` or start within the next 10 minutes, and that
    /// aren't cancelled, declined, all day or `longest` or more. Teams meetings first,
    /// then the one whose start is closest. Two level at the top is ambiguous.
    static func pick(_ events: [Event], at now: Date) -> Pick {
        let soon = now.addingTimeInterval(10 * 60)
        func key(_ e: Event) -> (Int, Double) { (e.teams ? 0 : 1, abs(e.start.timeIntervalSince(now))) }
        let candidates = events.indices
            .filter { let e = events[$0]; return e.skipReason == nil && e.start <= soon && e.end > now && e.end.timeIntervalSince(e.start) < longest }
            .sorted { key(events[$0]) < key(events[$1]) || (key(events[$0]) == key(events[$1]) && $0 < $1) }
        guard let first = candidates.first else { return Pick(index: nil, candidates: [], ambiguous: false) }
        if candidates.count > 1, key(events[candidates[1]]) == key(events[first]) {
            return Pick(index: nil, candidates: candidates, ambiguous: true)
        }
        return Pick(index: first, candidates: candidates, ambiguous: false)
    }

    static func isTeams(location: String?, teamsLink: Bool) -> Bool {
        teamsLink || (location?.range(of: "Microsoft Teams", options: .caseInsensitive) != nil)
    }

    // MARK: the window asked for

    /// The connector is asked for whole local days, so an event that began before
    /// `from` but is still on comes back too. Code narrows it down afterwards.
    static func queryRange(from: Date, to: Date, calendar: Calendar = .current) -> (Date, Date) {
        let start = calendar.startOfDay(for: from)
        let lastDay = calendar.startOfDay(for: max(from, to.addingTimeInterval(-1)))
        let end = calendar.date(byAdding: .day, value: 1, to: lastDay)!
        return (start, end)
    }

    static func iso(_ d: Date, timeZone: TimeZone = .current) -> String {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime]
        f.timeZone = timeZone
        return f.string(from: d)
    }

    static func prompt(after: Date, before: Date) -> String {
        """
        Use outlook_calendar_search to list my calendar events with afterDateTime "\(iso(after))", beforeDateTime "\(iso(before))", query "*", order "oldest", limit 25, offset 0. If the reply ends with a nextOffset, call it again with that offset until there is none. Also call get_me once.

        Reply with only this JSON, no other text:
        {"me": "<my email address from get_me>", "events": [<one object per event, in the order returned>]}
        Each event object has exactly these fields, copied from the tool's reply without changing them:
        {"subject": string or null, "start": {"dateTime": string, "timeZone": string}, "end": {"dateTime": string, "timeZone": string}, "organizer": {"name": string, "address": string} or null, "attendees": [{"name": string, "address": string}] (from namedAttendees, [] when null), "isAllDay": bool, "isCancelled": bool, "response": string or null (calendarOwnerResponse), "location": string or null, "teamsLink": bool}
        teamsLink is true when the event's summary contains "teams.microsoft.com". Never include the summary or any other text from it.
        Don't convert times or time zones. Don't add, drop, merge or reorder events.
        """
    }

    // MARK: checking the reply

    private struct RawTime: Decodable { var dateTime: String; var timeZone: String }
    /// Outlook leaves out what wasn't filled in: a title, a guest's name. Those come
    /// as null and are fine; the times and flags the pick depends on must be there.
    private struct RawPerson: Decodable {
        var name: String?
        var address: String?
        var person: Person { Person(name: name ?? "", address: address ?? "") }
    }
    private struct RawEvent: Decodable {
        var subject: String?
        var start: RawTime
        var end: RawTime
        var organizer: RawPerson?
        var attendees: [RawPerson]?
        var isAllDay: Bool
        var isCancelled: Bool
        var response: String?
        var location: String?
        var teamsLink: Bool
    }
    private struct RawReply: Decodable { var me: String; var events: [RawEvent] }

    /// Turns Claude's reply into events, or throws. Every event must be well formed
    /// and overlap `after`–`before`; one bad event rejects the whole reply.
    static func parse(reply: String, after: Date, before: Date) throws -> [Event] {
        let text = Notes.stripFences(reply)
        guard let open = text.firstIndex(of: "{"), let close = text.lastIndex(of: "}"), open < close else {
            throw NotesError("Claude's calendar reply had no JSON in it")
        }
        let raw: RawReply
        do {
            raw = try JSONDecoder().decode(RawReply.self, from: Data(text[open...close].utf8))
        } catch {
            throw NotesError("Claude's calendar reply wasn't in the expected form (\(describe(error)))")
        }
        let me = raw.me.trimmingCharacters(in: .whitespaces).lowercased()
        guard me.contains("@") else { throw NotesError("Claude's calendar reply didn't say which address is yours") }

        return try raw.events.enumerated().map { i, r in
            let n = i + 1
            guard let start = wallClock(r.start.dateTime, r.start.timeZone),
                  let end = wallClock(r.end.dateTime, r.end.timeZone) else {
                throw NotesError("event \(n) in Claude's calendar reply has a time that can't be read")
            }
            guard end >= start else { throw NotesError("event \(n) in Claude's calendar reply ends before it starts") }
            // Outlook counts the edges as in: yesterday's all-day event, ending at
            // midnight, comes back for today. It's dropped later, not an error.
            guard start <= before, end >= after else {
                throw NotesError("event \(n) in Claude's calendar reply is outside the time asked for")
            }
            let organizer = r.organizer.map(\.person)
            var seen: Set<String> = [me]
            var attendees: [Person] = []
            for p in (organizer.map { [$0] } ?? []) + (r.attendees ?? []).map(\.person) {
                let key = p.address.trimmingCharacters(in: .whitespaces).lowercased()
                guard !key.isEmpty, seen.insert(key).inserted else { continue }
                attendees.append(p)
            }
            let subject = (r.subject ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            return Event(title: subject.isEmpty ? untitled : subject, start: start, end: end, organizer: organizer, attendees: attendees,
                         teams: isTeams(location: r.location, teamsLink: r.teamsLink),
                         allDay: r.isAllDay, cancelled: r.isCancelled,
                         declined: r.response?.lowercased() == "declined")
        }
    }

    private static func describe(_ error: Error) -> String {
        switch error {
        case DecodingError.keyNotFound(let key, let c): return "missing \(path(c.codingPath + [key]))"
        case DecodingError.typeMismatch(_, let c), DecodingError.valueNotFound(_, let c): return "wrong type at \(path(c.codingPath))"
        case DecodingError.dataCorrupted(let c): return c.codingPath.isEmpty ? "not JSON" : "bad value at \(path(c.codingPath))"
        default: return error.localizedDescription
        }
    }

    private static func path(_ keys: [CodingKey]) -> String {
        keys.map { $0.intValue.map { "[\($0)]" } ?? ".\($0.stringValue)" }.joined().trimmingCharacters(in: ["."])
    }

    /// A wall-clock time in a named zone: an IANA name ("Australia/Sydney"),
    /// "UTC", or the Windows names Outlook uses ("AUS Eastern Standard Time").
    /// A trailing Z means UTC whatever the zone says.
    static func wallClock(_ dateTime: String, _ zoneName: String) -> Date? {
        var s = dateTime.trimmingCharacters(in: .whitespaces)
        var zone = timeZone(named: zoneName)
        if s.hasSuffix("Z") { s.removeLast(); zone = TimeZone(identifier: "UTC") }
        if let dot = s.firstIndex(of: ".") {
            let fraction = s[s.index(after: dot)...]
            guard !fraction.isEmpty, fraction.allSatisfy(\.isNumber) else { return nil }
            s = String(s[..<dot])
        }
        guard let zone else { return nil }
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.calendar = Calendar(identifier: .gregorian)
        f.timeZone = zone
        f.dateFormat = "yyyy-MM-dd'T'HH:mm:ss"
        return f.date(from: s)
    }

    static func timeZone(named name: String) -> TimeZone? {
        let name = name.trimmingCharacters(in: .whitespaces)
        if name.contains("/") || name == "UTC" || name == "GMT", let z = TimeZone(identifier: name) { return z }
        return ICU.zone(forWindowsID: name).flatMap(TimeZone.init(identifier:))
    }

    /// ICU (in libicucore, part of macOS) knows the Windows zone names; Foundation doesn't.
    private enum ICU {
        typealias Fn = @convention(c) (UnsafePointer<UInt16>, Int32, UnsafePointer<CChar>?,
                                       UnsafeMutablePointer<UInt16>, Int32, UnsafeMutablePointer<Int32>) -> Int32
        static let fn: Fn? = {
            guard let lib = dlopen("/usr/lib/libicucore.dylib", RTLD_NOW),
                  let sym = dlsym(lib, "ucal_getTimeZoneIDForWindowsID") else { return nil }
            return unsafeBitCast(sym, to: Fn.self)
        }()

        static func zone(forWindowsID id: String) -> String? {
            guard let fn, !id.isEmpty else { return nil }
            let input = Array(id.utf16)
            var out = [UInt16](repeating: 0, count: 64)
            var status: Int32 = 0
            let n = input.withUnsafeBufferPointer { fn($0.baseAddress!, Int32(input.count), nil, &out, Int32(out.count), &status) }
            guard status <= 0, n > 0 else { return nil }
            return String(utf16CodeUnits: out, count: Int(n))
        }
    }

    // MARK: running Claude

    /// Asks Claude Code for the events overlapping `from`–`to` (as whole local days).
    static func lookup(from: Date, to: Date) throws -> Lookup {
        let (after, before) = queryRange(from: from, to: to)
        let claude = try Notes.findClaude()
        // A neutral, empty working folder: nothing for Claude to read there.
        let cwd = FileManager.default.temporaryDirectory.appendingPathComponent("minutely-calendar", isDirectory: true)
        try FileManager.default.createDirectory(at: cwd, withIntermediateDirectories: true)
        let promptURL = cwd.appendingPathComponent("prompt-\(getpid()).txt")
        try prompt(after: after, before: before).write(to: promptURL, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: promptURL) }

        // Not `--tools ""`: it hides the connector's tools too. Built-in tools that
        // need permission are refused in -p, and the working folder is empty.
        let args = [
            "-p",
            "--allowedTools=" + tools.joined(separator: ","), // with "=": the flag takes several values
            "--setting-sources", "",        // no user/project settings or hooks; claude.ai connectors still load
            "--no-session-persistence",
            "--output-format", "json",
            "--model", "haiku",
        ]
        let started = Date()
        let out = try Notes.run(claude, args, cwd: cwd, stdin: promptURL, timeout: timeout)
        let seconds = Date().timeIntervalSince(started)

        guard let result = (try? JSONSerialization.jsonObject(with: Data(out.stdout.utf8))) as? [String: Any] else {
            let detail = [out.stderr, out.stdout].map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .first { !$0.isEmpty } ?? "no output"
            throw NotesError("Claude Code failed (exit \(out.status)): \(detail)")
        }
        let text = (result["result"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = text.lowercased()
        if result["is_error"] as? Bool == true || text.isEmpty {
            if lower.contains("login") || lower.contains("log in") || lower.contains("logged in") || lower.contains("auth") {
                throw NotesError("Claude Code isn't logged in (\(text)). Run `claude` once and log in with your work account.")
            }
            throw NotesError("Claude Code returned an error: \(text.isEmpty ? "empty result" : text)")
        }
        if !text.contains("{") && (lower.contains("not available") || lower.contains("no such tool") || lower.contains("don't have access")) {
            throw NotesError("Claude couldn't reach the calendar. Check the Microsoft 365 connector is connected in claude.ai (Settings > Connectors).")
        }
        let events = try parse(reply: text, after: after, before: before)
        return Lookup(events: events, seconds: seconds, costUSD: result["total_cost_usd"] as? Double)
    }

    // MARK: JSON for the app and event.json

    static func json(_ e: Event) -> [String: Any] {
        func person(_ p: Person) -> [String: Any] { ["name": p.name, "address": p.address] }
        var d: [String: Any] = [
            "title": e.title, "start": iso(e.start), "end": iso(e.end),
            "organizer": e.organizer.map(person) ?? NSNull(),
            "attendees": e.attendees.map(person),
            "teams": e.teams, "all_day": e.allDay, "cancelled": e.cancelled, "declined": e.declined,
        ]
        if let r = e.skipReason { d["skip"] = r }
        return d
    }

    // MARK: a recording's event (event.json)

    /// `<session>/event.json`: the meeting a recording belongs to. Written by the
    /// lookup when it ends, and rewritten by the app's scratchpad on Change.
    /// `{"version": 1, "at", "event": {…} or null, "picked_by": "calendar" | "you" | "check" | null,
    ///   "ambiguous", "choices": [{…}], "error"?, "why"?}`. Event objects are `json(Event)`.
    /// "check" is `checkPick` taking the calendar's pick off, saying `why`.
    static func eventFile(_ session: URL) -> URL { session.appendingPathComponent("event.json") }
    /// Holds the lookup's pid while it runs, so the notes can wait for it.
    static func markerFile(_ session: URL) -> URL { session.appendingPathComponent(".event-lookup") }

    /// Whether a recording looks up its event: "Use my calendar" in Settings. Unset
    /// means on when the connector is connected (checked by the lookup itself).
    static var useCalendar: Bool? { Settings.current.useCalendar }

    /// What the scratchpad's Change list offers: the pick's candidates first, then
    /// other events on within an hour of `at`, closest first. Never skipped ones.
    static func choices(_ events: [Event], at: Date) -> [Int] {
        let candidates = pick(events, at: at).candidates
        let near = events.indices
            .filter { i in
                let e = events[i]
                return e.skipReason == nil && !candidates.contains(i)
                    && e.start <= at.addingTimeInterval(3600) && e.end >= at.addingTimeInterval(-3600)
            }
            .sorted { abs(events[$0].start.timeIntervalSince(at)) < abs(events[$1].start.timeIntervalSince(at)) }
        return candidates + near
    }

    /// What Sync with calendar offers for a past recording: the pick's candidates
    /// first, then every other event in the range, closest to `at` first. Never skipped ones.
    static func ranked(_ events: [Event], at: Date) -> [Int] {
        let candidates = pick(events, at: at).candidates
        let rest = events.indices
            .filter { events[$0].skipReason == nil && !candidates.contains($0) }
            .sorted { abs(events[$0].start.timeIntervalSince(at)) < abs(events[$1].start.timeIntervalSince(at)) }
        return candidates + rest
    }

    /// event.json for a lookup's result.
    static func document(events: [Event], at: Date) -> [String: Any] {
        let pick = pick(events, at: at)
        let event = pick.index.map { json(events[$0]) }
        return ["version": 1, "at": iso(at), "event": event ?? NSNull(),
                "picked_by": event == nil ? NSNull() : "calendar", "ambiguous": pick.ambiguous,
                "choices": choices(events, at: at).map { json(events[$0]) }]
    }

    static func document(error: String, at: Date) -> [String: Any] {
        ["version": 1, "at": iso(at), "event": NSNull(), "picked_by": NSNull(), "ambiguous": false,
         "choices": [Any](), "error": error]
    }

    // MARK: checking the pick against who was on the call

    /// Whether anyone Teams showed on the call was invited, the organizer included. Nil when
    /// that can't be told: no names from Teams, or nobody named on the invite.
    static func anyoneInvited(onCall: [String], invited: [String]) -> Bool? {
        let call = onCall.map(VoiceNames.words).filter { !$0.isEmpty }
        let invite = invited.map(VoiceNames.words).filter { !$0.isEmpty }
        guard !call.isEmpty, !invite.isEmpty else { return nil }
        // The same words ("Shah, Priya" is Priya Shah), or one name inside the other
        // ("Priya Shah" and "Priya K. Shah"); a first name alone isn't enough.
        func same(_ a: [String], _ b: [String]) -> Bool {
            let (short, long) = a.count <= b.count ? (a, b) : (b, a)
            return a == b || (short.count >= 2 && Set(short).isSubset(of: Set(long)))
        }
        return call.contains { person in invite.contains { same(person, $0) } }
    }

    /// The calendar picked the meeting by its time alone, but Teams showed people on the call
    /// and none of them were invited: it's another call. Returns event.json with the event
    /// taken off and the choices kept, or nil to leave it. A meeting you picked stays.
    static func checked(_ doc: [String: Any], onCall: [String]) -> [String: Any]? {
        guard doc["picked_by"] as? String == "calendar", let meeting = Notes.meeting(document: doc),
              anyoneInvited(onCall: onCall, invited: meeting.invited + [meeting.organizer].compactMap { $0 }) == false
        else { return nil }
        var doc = doc
        doc["event"] = NSNull()
        doc["picked_by"] = "check"
        doc["why"] = "nobody on the call was invited"
        return doc
    }

    /// `checked` on a session's event.json and teams.jsonl, so the notes don't use
    /// another meeting's title or invite list. Before the voices are named, since they use it.
    static func checkPick(session: URL) {
        let file = eventFile(session)
        guard TeamsTiles.enabled,
              let onCall = VoiceNames.timeline(session: session)?.names,
              let data = try? Data(contentsOf: file),
              let doc = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let updated = checked(doc, onCall: onCall)
        else { return }
        do {
            try write(updated, to: file)
            // Never names or titles: this goes in the log.
            eprint("calendar: the meeting picked by its time isn't this call: nobody on it was invited (\(onCall.count) seen in Teams)\n")
        } catch {
            eprint("calendar: can't write event.json: \(error.localizedDescription)\n")
        }
    }

    static func write(_ document: [String: Any], to url: URL) throws {
        let data = try JSONSerialization.data(withJSONObject: document, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        try data.write(to: url, options: .atomic) // a temporary file and a rename
    }

    /// `notes calendar --session <dir> --at <time>`, started by the recorder in its
    /// own process so a recording that stops never waits for Claude. Writes
    /// event.json (with an error when there's no calendar) and removes the marker.
    static func forSession(_ session: URL, at: String?) -> Never {
        // A Ctrl-C meant for `notes start --fg` mustn't cut the lookup short.
        signal(SIGINT, SIG_IGN)
        signal(SIGHUP, SIG_IGN)
        let marker = markerFile(session)
        func finish(_ status: Int32) -> Never { // exit() skips defer
            try? FileManager.default.removeItem(at: marker)
            exit(status)
        }
        let now = at.flatMap { parseTime($0) } ?? Date()
        let document: [String: Any]
        if useCalendar == nil, Check.calendar().state != "ok" {
            document = Self.document(error: "Microsoft 365 isn't connected in Claude", at: now)
        } else {
            do {
                let result = try lookup(from: now, to: now.addingTimeInterval(60))
                document = Self.document(events: result.events, at: now)
            } catch {
                document = Self.document(error: error.localizedDescription, at: now)
            }
        }
        let file = eventFile(session)
        // Already chosen by you: don't overwrite it.
        if let old = try? Data(contentsOf: file),
           let o = try? JSONSerialization.jsonObject(with: old) as? [String: Any], o["picked_by"] as? String == "you" {
            finish(0)
        }
        do { try write(document, to: file) } catch {
            eprint("notes: can't write \(file.path): \(error.localizedDescription)\n")
            finish(1)
        }
        finish(0)
    }

    /// Waits for the lookup, then checks its pick against who was on the call
    /// (`checkPick`): what anything that reads the meeting calls first.
    static func settle(session: URL) {
        waitForLookup(session: session)
        checkPick(session: session)
    }

    /// Before the notes are written: if the recording's lookup is still running,
    /// wait for it, up to the lookup's own timeout from when it started.
    static func waitForLookup(session: URL) {
        let marker = markerFile(session)
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: marker.path) else { return }
        let started = attributes[.modificationDate] as? Date ?? Date()
        let deadline = started.addingTimeInterval(timeout + 15)
        let pid = (try? String(contentsOf: marker, encoding: .utf8)).flatMap { Int32($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
        var said = false
        while FileManager.default.fileExists(atPath: marker.path), Date() < deadline {
            if let pid, !isAlive(pid) { break }
            if !said {
                Notes.status("Waiting for the calendar…")
                said = true
            }
            usleep(500_000)
        }
    }

    // MARK: `notes calendar`

    /// "10:30" (today), "2026-12-15 10:30", "2026-12-15" or ISO 8601.
    static func parseTime(_ s: String, now: Date = Date()) -> Date? {
        let iso = ISO8601DateFormatter()
        if let d = iso.date(from: s) { return d }
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = .current
        for format in ["yyyy-MM-dd HH:mm", "yyyy-MM-dd'T'HH:mm", "yyyy-MM-dd'T'HH:mm:ss", "yyyy-MM-dd"] {
            f.dateFormat = format
            if let d = f.date(from: s) { return d }
        }
        f.dateFormat = "HH:mm"
        if let t = f.date(from: s) {
            let c = Calendar.current.dateComponents([.hour, .minute], from: t)
            return Calendar.current.date(bySettingHour: c.hour!, minute: c.minute!, second: 0, of: now)
        }
        return nil
    }

    static func run(from: String?, to: String?, at: String?, json asJSON: Bool) {
        func bad(_ message: String) -> Never {
            if asJSON { emit(["ok": false, "error": message]); exit(1) }
            fail(message)
        }
        func time(_ s: String?, _ flag: String) -> Date? {
            guard let s else { return nil }
            guard let d = parseTime(s) else { bad("\(flag) \(s): use HH:mm, yyyy-MM-dd HH:mm or ISO 8601") }
            return d
        }
        let now = time(at, "--at") ?? Date()
        let start = time(from, "--from") ?? Calendar.current.startOfDay(for: now)
        let end = time(to, "--to") ?? Calendar.current.date(byAdding: .day, value: 1, to: Calendar.current.startOfDay(for: start))!
        guard end > start else { bad("--to must be after --from") }

        if !asJSON { Notes.status("Asking Claude for your calendar…") }
        let result: Lookup
        do { result = try lookup(from: start, to: end) } catch { bad(error.localizedDescription) }
        let events = result.events.filter { $0.start < end && $0.end > start }
        let pick = pick(events, at: now)

        if asJSON {
            emit(["ok": true, "from": iso(start), "to": iso(end), "at": iso(now),
                  "events": events.map(json), "pick": pick.index.map { $0 as Any } ?? NSNull(),
                  "candidates": pick.candidates, "ambiguous": pick.ambiguous, "ranked": ranked(events, at: now),
                  "seconds": tenths(result.seconds), "cost_usd": result.costUSD.map { $0 as Any } ?? NSNull()])
            return
        }
        let hm = DateFormatter()
        hm.dateFormat = "HH:mm"
        var head = "\(events.count) event\(events.count == 1 ? "" : "s") from \(iso(start)) to \(iso(end))"
        head += String(format: " (%.0fs", result.seconds)
        if let c = result.costUSD { head += String(format: ", $%.3f", c) }
        print(head + ")")
        for (i, e) in events.enumerated() {
            let mark = i == pick.index ? "→" : pick.candidates.contains(i) ? "?" : " "
            let when = e.allDay ? "all day    " : "\(hm.string(from: e.start))–\(hm.string(from: e.end))"
            var info = [e.teams ? "Teams" : nil, "\(e.attendees.count) other\(e.attendees.count == 1 ? "" : "s")"].compactMap { $0 }
            if let r = e.skipReason { info.append(r) }
            print("\(mark) \(when)  \(e.title)  (\(info.joined(separator: ", ")))")
        }
        let at = hm.string(from: now)
        if let i = pick.index {
            print("At \(at): \(events[i].title)")
        } else if pick.ambiguous {
            print("At \(at): \(pick.candidates.count) equally likely, the scratchpad would ask")
        } else {
            print("At \(at): no meeting on")
        }
    }
}
