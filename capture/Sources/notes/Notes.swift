import Foundation

/// Milestone 2: turn a session's transcript into meeting notes with the
/// user's installed Claude Code (`claude -p`), and save them.
enum Notes {
    /// The note taker's name, used in place of "Me": MINUTELY_USER_NAME, else the
    /// app's setting, else the first name of the macOS account's full name.
    static var userName: String {
        if let n = Settings.value(ProcessInfo.processInfo.environment["MINUTELY_USER_NAME"]) { return n }
        if let n = Settings.value(Settings.current.userName) { return n }
        return NSFullUserName().split(separator: " ").first.map(String.init) ?? "Me"
    }

    /// Rules that hold for every template. Sent as the system prompt to
    /// `claude -p`, and printed at the top of `notes prompt` for pasting.
    /// With a calendar meeting the rules about names follow its invite list. With
    /// `voices` (the transcript's labels other than Me and Others, milestone 6)
    /// the transcript was sorted by voice, and the rules say how to read that.
    static func rules(meeting: Meeting? = nil, voices: [String] = []) -> String {
        let me = userName
        return """
        You turn meeting transcripts into meeting notes.

        About the transcript:
        - It comes from speech recognition of a call recorded on my laptop, as lines of `[HH:MM:SS] Speaker: text`.
        \(speakerRules(me: me, voices: voices))
        - Speech recognition makes mistakes. Read past obvious mis-hearings, but don't build facts on them.
        - Calls taken without headphones can echo, so the same sentence may appear under both Me and someone else a moment apart. Treat that as one thing said once.
        - Short phrases repeated in long silences ("Thank you.", "Bye.") are recognition noise; ignore them.

        About my notes, when there are any:
        - They are lines I typed during the meeting, as `[HH:MM:SS] text`, timed from the start of the recording like the transcript. The time is when I started typing, so what they refer to was usually said just before it.
        - They show what I thought mattered. Cover each one in the notes, expanded from what was said around its time.
        - They are shorthand. Read them together with the transcript, and don't build anything on a note the transcript doesn't back up: keep it as I wrote it.
        - Their times are not transcript times: never copy one into the notes.

        Rules for the notes:
        - The notes are shared with the other people on the call. Refer to me as \(me), never as "Me", "I" or "the user".
        - Never invent anything: no decisions, tasks, owners, names, dates or numbers that aren't in the transcript or my own notes.
        \(nameRules(meeting, voices: voices))
        - Timestamps must be copied from the start of a transcript line. Never estimate one.
        - If the call has no clear outcome, say so rather than making one up.
        - Reply with the Markdown notes only: no preamble, no closing remarks, no code fences around them.
        """
    }

    /// Who the transcript's labels are. Without voices, "Others" is everyone else
    /// mixed together; with them, each label is one voice, named or not.
    static func speakerRules(me: String, voices: [String]) -> String {
        let meLine = #"- "Me" is me, \#(me), the person taking the notes."#
        guard !voices.isEmpty else {
            return meLine + #" "Others" is everyone else on the call mixed together, so it can be several different people."#
        }
        let names = voices.filter { !isUnnamedVoice($0) }
        var lines = [meLine + " Everyone else's lines were sorted by voice before you got them:"]
        if !names.isEmpty {
            lines.append(#"  - A line labelled with a name (here: \#(names.joined(separator: "; "))) is that person's: the voice was matched to them from the meeting app, from what was said, or by me. Trust these names."#)
        }
        lines += [
            #"  - "Speaker 1", "Speaker 2" and so on are voices whose name isn't known. The same label is the same voice all through the call."#,
            #"  - "Others" lines couldn't be put to a voice, and may be anyone but me."#,
            #"  - A label can be a meeting room rather than a person: then several people speak under it."#,
            #"  - Sorting voices goes wrong now and then, mostly on short replies and when people talk over each other: a short line can land under the wrong label, and rarely two people share one. If a line plainly isn't its label's (it answers a question that label just put to someone else by name, or it answers to someone else's name), don't credit it to that label."#,
        ]
        return lines.joined(separator: "\n")
    }

    /// A voice label with no name: `Speaker 3`.
    static func isUnnamedVoice(_ label: String) -> Bool {
        label.wholeMatch(of: #/Speaker \d+/#) != nil
    }

    /// The transcript's speaker labels other than Me and Others, in order of first
    /// appearance: names and `Speaker N` once the Others track is sorted by voice.
    static func voices(transcript: String) -> [String] {
        var seen: [String] = []
        for line in transcript.split(separator: "\n") {
            guard let m = line.prefixMatch(of: #/\[\d\d:\d\d:\d\d\]\s*([^:]+):/#) else { continue }
            let label = m.1.trimmingCharacters(in: .whitespaces)
            if label != "Me", label != "Others", !label.isEmpty, !seen.contains(label) { seen.append(label) }
        }
        return seen
    }

    /// The voices in a session's transcript.
    static func voices(session: URL) -> [String] {
        (try? String(contentsOf: session.appendingPathComponent("transcript.txt"), encoding: .utf8)).map(voices(transcript:)) ?? []
    }

    /// The rules about naming people. Without a meeting, a name must be said in the
    /// transcript. With one, the invite list adds spellings and, for a 1:1, who
    /// "Others" is. With voices, a voice's name labels its lines, and the rest is as
    /// in a group call. These win over anything a template says about names.
    static func nameRules(_ meeting: Meeting?, voices: [String] = []) -> String {
        if !voices.isEmpty { return voiceNameRules(meeting, voices: voices) }
        guard let meeting else {
            return #"- Use another person's name only if it is said in the transcript and it's clear the line is theirs. Otherwise say "Others" or "Unassigned"."#
        }
        var lines = [
            #"- The recording was made during the calendar meeting in <meeting>. Its invite list is who was invited, not who joined: some may not have joined, and others may have joined."#,
        ]
        if let other = meeting.onlyOther {
            lines += [
                #"- This is a 1:1: \#(other) is the only other person invited. Everything "Others" says is \#(other)'s, and tasks "Others" takes on are \#(other)'s, unless the transcript clearly shows someone else speaking (they introduce themselves, are greeted, or \#(other) is talked about as not there). From then on, name a line only when it's clear whose it is, as in a group call."#,
            ]
        } else {
            lines += [
                #"- "Others" is several people. Name the person behind an Others line, or the owner of a task, only when the transcript settles it: they introduce themselves; they're greeted or asked something by name and the next Others line answers; or a task is handed to them by name and they accept it. When one of these settles it, do use the name, for that exchange only: the next Others lines may be someone else, above all when a question goes to the whole call. Otherwise say "Others" or "Unassigned"."#,
                #"- A name may only be one in the invite list or said in the transcript. Being invited is never a reason to say someone spoke, agreed or took on a task, and neither is a line fitting someone's job or team (someone speaking "from the sales side" isn't necessarily the sales lead): several people may speak for the same area."#,
            ]
        }
        lines += [
            #"- Speech recognition often mishears names, so a name in the transcript that sounds like someone in the invite list ("Shawn" for Sean, "Pria" for Priya) is that person: use them as you would if the name were heard right, and spell it as the invite list does."#,
            #"- A wrong name does more harm than a missing one, since these notes are shared with the people named. When in doubt, leave the name out."#,
        ]
        return lines.joined(separator: "\n")
    }

    /// The rules about naming people in a transcript sorted by voice. A 1:1 gets no
    /// rule of its own: with more than one label, someone else spoke too.
    static func voiceNameRules(_ meeting: Meeting?, voices: [String]) -> String {
        let named = voices.contains { !isUnnamedVoice($0) }
        var lines: [String] = []
        if named {
            lines.append(#"- When it matters who said something, decided something or took on a task, use the name that labels the line."#)
        }
        lines += [
            #"- Never write a voice label like "Speaker 2" anywhere in the notes, the summary included. A voice with no name is "Others" there, or leave out who said it; a task it takes on is owned by "Others" or "Unassigned"."#,
            #"- "Speaker N" and "Others" lines stay unnamed, with two exceptions: the speaker introduces themselves by name (then use it for what they say in that exchange), or a task is handed to someone by name and the very next line accepts it (then that person owns that task, and nothing more). Nothing else is enough: not being greeted, asked something or thanked by name, not who was invited, not who's left over. Never give such a line a name that already labels another voice."#,
            #"- One voice is one person, so a task accepted with "I" or "I'll" belongs to the voice that says it, not to whoever was named earlier in the call. If the only reason for an owner's name is a line from another part of the call, the owner is "Others"."#,
            #"- Don't write about who a voice might be, or that it's unclear. People who are only talked about keep their names ("send it to Priya")."#,
            #"- A line fitting someone's job or team is never a reason to name it: several people may speak for the same area."#,
        ]
        if let meeting {
            lines.insert(#"- The recording was made during the calendar meeting in <meeting>. Its invite list is who was invited, not who joined: some may not have joined, and others may have joined."#, at: 0)
            lines += [
                #"- A name may only be one that labels a voice, one in the invite list, or one said in the transcript. Being invited is never a reason to say someone spoke, agreed or took on a task."#,
                #"- Speech recognition often mishears names, so a name in the transcript that sounds like someone in the invite list ("Shawn" for Sean, "Pria" for Priya) is that person: use them as you would if the name were heard right, and spell it as the invite list does."#,
            ]
        } else {
            lines.append(#"- A name may only be one that labels a voice or one said in the transcript."#)
        }
        lines.append(#"- A wrong name does more harm than a missing one, since these notes are shared with the people named. When in doubt, leave the name out."#)
        return lines.joined(separator: "\n")
    }

    // MARK: the calendar meeting

    /// What the notes get from a recording's calendar event (event.json): the
    /// title and the names of the people invited, never their addresses.
    struct Meeting: Equatable {
        var title: String
        var organizer: String?
        /// The names of everyone invited apart from me, the organizer included.
        var invited: [String]
        /// Invitees with only an address: counted, not named.
        var unnamed = 0

        /// Above this many invitees only the title and organizer are sent.
        static let maxInvited = 25

        var count: Int { invited.count + unnamed }

        /// The event had no title, so Claude's own stays on the notes.
        var untitled: Bool { title == CalendarLookup.untitled }

        /// The other person in a 1:1: exactly one person invited apart from me.
        var onlyOther: String? { count == 1 ? invited.first : nil }

        /// The `<meeting>` block that goes before the transcript.
        var block: String {
            var lines = untitled ? [] : ["Title: \(title)"]
            if let organizer { lines.append("Organizer: \(organizer)") }
            if count > Meeting.maxInvited {
                lines.append("Invited: \(count) people, too many to list")
            } else if count == 0 {
                lines.append("Invited: nobody apart from me")
            } else {
                var list = invited
                if unnamed > 0 { list.append("\(unnamed) more with no name given") }
                lines.append("Invited, apart from me: \(list.joined(separator: "; "))")
            }
            return "<meeting>\n" + lines.joined(separator: "\n") + "\n</meeting>"
        }
    }

    /// The meeting in a session's event.json, or nil when there's none: no file,
    /// no event picked, or "Not a calendar meeting".
    static func meeting(session: URL) -> Meeting? {
        guard let data = try? Data(contentsOf: CalendarLookup.eventFile(session)),
              let doc = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return meeting(document: doc)
    }

    static func meeting(document doc: [String: Any]) -> Meeting? {
        guard let event = doc["event"] as? [String: Any],
              let title = (event["title"] as? String).map(tidy), !title.isEmpty else { return nil }
        func name(_ p: Any?) -> String? {
            ((p as? [String: Any])?["name"] as? String).map(tidy).flatMap { $0.isEmpty ? nil : $0 }
        }
        var m = Meeting(title: title, organizer: name(event["organizer"]), invited: [])
        for p in (event["attendees"] as? [Any]) ?? [] {
            if let n = name(p) {
                if !m.invited.contains(n) { m.invited.append(n) }
            } else {
                m.unnamed += 1
            }
        }
        return m
    }

    private static func tidy(_ s: String) -> String { s.split(whereSeparator: \.isWhitespace).joined(separator: " ") }

    static var timeout: TimeInterval {
        ProcessInfo.processInfo.environment["MINUTELY_CLAUDE_TIMEOUT"].flatMap(TimeInterval.init) ?? 300
    }

    /// Defaults from the app's settings, else "default" and "sonnet".
    struct Options {
        var template = Settings.value(Settings.current.template) ?? "default"
        var model = Settings.value(Settings.current.model) ?? "sonnet"
    }

    // MARK: prompt

    /// The user prompt: template body, then my bullets (if any), the calendar
    /// meeting (if any), then the transcript.
    static func prompt(session: URL, template: String) throws -> String {
        let transcriptURL = session.appendingPathComponent("transcript.txt")
        guard let transcript = try? String(contentsOf: transcriptURL, encoding: .utf8) else {
            throw NotesError("no transcript.txt in \(session.path). Run `notes transcribe \(session.path)` first.", fallbackHelps: false)
        }
        guard !transcript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw NotesError("transcript.txt is empty: nothing was heard in this session", fallbackHelps: false)
        }
        var parts = [try loadTemplate(template).trimmingCharacters(in: .whitespacesAndNewlines)]
        if let bullets = try? String(contentsOf: session.appendingPathComponent("bullets.md"), encoding: .utf8),
           !bullets.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            parts.append("""
            Here are my own notes, typed during the meeting.

            <my_notes>
            \(bullets.trimmingCharacters(in: .whitespacesAndNewlines))
            </my_notes>
            """)
        }
        if let meeting = meeting(session: session) {
            let title = meeting.untitled ? "" : " Its title is used as the notes' title."
            parts.append("The calendar meeting this was recorded during.\(title)\n\n" + meeting.block)
        }
        parts.append("<transcript>\n\(transcript.trimmingCharacters(in: .whitespacesAndNewlines))\n</transcript>")
        return parts.joined(separator: "\n\n") + "\n"
    }

    /// What `notes prompt` prints: everything needed to paste into claude.ai.
    static func pastePrompt(session: URL, template: String) throws -> String {
        rules(meeting: meeting(session: session), voices: voices(session: session)) + "\n\n" + (try prompt(session: session, template: template))
    }

    /// Looks in the user's templates folder first, then the bundled `templates/` folder.
    static func loadTemplate(_ name: String) throws -> String {
        let file = name.hasSuffix(".md") ? name : name + ".md"
        let dirs = templateDirs()
        for d in dirs {
            if let s = try? String(contentsOf: d.appendingPathComponent(file), encoding: .utf8) { return s }
        }
        throw NotesError("template '\(name)' not found in \(dirs[0].path) or the bundled templates folder", fallbackHelps: false)
    }

    /// Template names (without `.md`) from every templates folder, sorted, without duplicates.
    static func templateNames() -> [String] {
        let names = templateDirs().flatMap { d in
            ((try? FileManager.default.contentsOfDirectory(atPath: d.path)) ?? [])
                .filter { $0.hasSuffix(".md") && !$0.hasPrefix(".") }
                .map { String($0.dropLast(3)) }
        }
        return Array(Set(names)).sorted()
    }

    /// The user's templates folder, MINUTELY_TEMPLATES, then the bundled ones.
    static func templateDirs() -> [URL] {
        var dirs = [Paths.root.appendingPathComponent("templates", isDirectory: true)]
        if let env = ProcessInfo.processInfo.environment["MINUTELY_TEMPLATES"] {
            dirs.append(URL(fileURLWithPath: env, isDirectory: true))
        }
        // Bundled templates: in the app, Minutely.app/Contents/Resources/templates next to
        // Contents/MacOS/notes; otherwise walk up from the binary (capture/.build/…/notes)
        // to the repo's templates/.
        var dir = URL(fileURLWithPath: Bundle.main.executablePath ?? CommandLine.arguments[0])
            .resolvingSymlinksInPath().deletingLastPathComponent()
        dirs.append(dir.deletingLastPathComponent().appendingPathComponent("Resources/templates", isDirectory: true))
        while dir.path != "/" {
            dirs.append(dir.appendingPathComponent("templates", isDirectory: true))
            dir = dir.deletingLastPathComponent()
        }
        return dirs
    }

    // MARK: summarise

    struct Summary {
        var file: URL          // the meeting file in the notes folder
        var title: String?     // the notes' `# ` heading
        var seconds: Double    // how long Claude Code took
        var costUSD: Double?   // usage equivalent, as Claude Code reports it
    }

    /// Runs Claude Code on the session and writes notes.md, claude.json and the meeting file.
    @discardableResult
    static func summarise(session: URL, options: Options) throws -> Summary {
        CalendarLookup.waitForLookup(session: session)
        VoiceClues.apply(session: session)
        let meeting = meeting(session: session)
        let userPrompt = try prompt(session: session, template: options.template)
        let promptURL = session.appendingPathComponent("prompt.txt")
        try userPrompt.write(to: promptURL, atomically: true, encoding: .utf8)

        let claude = try findClaude()
        let version = (try? run(claude, ["--version"], cwd: session, stdin: nil, timeout: 30).stdout)?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? "unknown"
        let args = [
            "-p",
            "--tools", "",                  // no tools: it can only read the prompt and write text
            "--strict-mcp-config",          // no MCP servers
            "--setting-sources", "",        // no user/project settings, so no hooks; the login still works
            "--no-session-persistence",
            "--output-format", "json",
            "--model", options.model,
            "--append-system-prompt", rules(meeting: meeting, voices: voices(session: session)),
        ]
        status("Writing notes with Claude Code (\(options.model))…")
        let started = Date()
        let out = try run(claude, args, cwd: session, stdin: promptURL, timeout: timeout)
        let seconds = Date().timeIntervalSince(started)

        // Keep the raw result whatever happened, with the version and timing alongside.
        let raw = try? JSONSerialization.jsonObject(with: Data(out.stdout.utf8))
        let record: [String: Any] = [
            "claude_version": version,
            "model_requested": options.model,
            "template": options.template,
            "seconds": (seconds * 10).rounded() / 10,
            "exit_status": Int(out.status),
            "output": raw ?? out.stdout,
            "stderr": out.stderr,
        ]
        if let d = try? JSONSerialization.data(withJSONObject: record, options: [.prettyPrinted, .sortedKeys]) {
            try? d.write(to: session.appendingPathComponent("claude.json"))
        }

        guard let result = raw as? [String: Any] else {
            let detail = [out.stderr, out.stdout].map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .first { !$0.isEmpty } ?? "no output"
            throw NotesError("Claude Code failed (exit \(out.status)): \(detail)")
        }
        let text = (result["result"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if result["is_error"] as? Bool == true || text.isEmpty {
            let lower = text.lowercased()
            if lower.contains("login") || lower.contains("log in") || lower.contains("logged in") || lower.contains("auth") {
                throw NotesError("Claude Code isn't logged in (\(text)). Run `claude` once and log in with your work account.")
            }
            throw NotesError("Claude Code returned an error: \(text.isEmpty ? "empty result" : text)")
        }

        let notes = titled(stripFences(text), heading(session: session, meeting: meeting))
        try (notes + "\n").write(to: session.appendingPathComponent("notes.md"), atomically: true, encoding: .utf8)
        let file = try writeMeetingFile(session: session, notes: notes, options: options,
                                        model: (result["modelUsage"] as? [String: Any])?.keys.first ?? options.model)
        let cost = result["total_cost_usd"] as? Double
        var summary = String(format: "Done in %.0fs", seconds)
        if let cost { summary += String(format: " (usage equivalent to $%.3f)", cost) }
        status(summary)
        return Summary(file: file, title: title(of: notes), seconds: seconds, costUSD: cost)
    }

    /// Saves notes written elsewhere (pasted from claude.ai) as the session's meeting file.
    @discardableResult
    static func save(session: URL, notes raw: String) throws -> Summary {
        var notes = stripFences(raw.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !notes.isEmpty else { throw NotesError("no notes to save", fallbackHelps: false) }
        notes = titled(notes, heading(session: session, meeting: meeting(session: session)))
        try (notes + "\n").write(to: session.appendingPathComponent("notes.md"), atomically: true, encoding: .utf8)
        let file = try writeMeetingFile(session: session, notes: notes, options: Options(template: "pasted"), model: "pasted")
        return Summary(file: file, title: title(of: notes), seconds: 0, costUSD: nil)
    }

    static let fallbackHint = "The transcript is safe. To write the notes by hand instead: notes prompt <session> | pbcopy, then paste into claude.ai."

    // MARK: meeting file

    static var notesDir: URL {
        if let p = Settings.value(ProcessInfo.processInfo.environment["MINUTELY_NOTES_DIR"]) { return URL(fileURLWithPath: p, isDirectory: true) }
        if let p = Settings.value(Settings.current.notesFolder) { return URL(fileURLWithPath: p, isDirectory: true) }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Documents/Meeting Notes", isDirectory: true)
    }

    /// The notes' title: the one given in the app's Rename (the session's
    /// title.txt), else the calendar event's, else nil (Claude's own stays).
    static func heading(session: URL, meeting: Meeting?) -> String? {
        let renamed = (try? String(contentsOf: session.appendingPathComponent("title.txt"), encoding: .utf8))?
            .split(whereSeparator: \.isWhitespace).joined(separator: " ")
        if let renamed, !renamed.isEmpty { return renamed }
        return meeting.flatMap { $0.untitled ? nil : $0.title }
    }

    /// The notes with their first `# ` heading set to the calendar event's title
    /// (one added if there's none), so a recurring meeting always has the same name.
    static func titled(_ notes: String, _ title: String?) -> String {
        guard let title, !title.isEmpty else { return notes }
        var lines = notes.components(separatedBy: "\n")
        if let i = lines.firstIndex(where: { $0.hasPrefix("# ") }) {
            lines[i] = "# \(title)"
            return lines.joined(separator: "\n")
        }
        return "# \(title)\n\n" + notes
    }

    /// The first `# ` heading of the notes.
    static func title(of notes: String) -> String? {
        notes.split(separator: "\n").first { $0.hasPrefix("# ") }
            .map { String($0.dropFirst(2)).trimmingCharacters(in: .whitespaces) }
            .flatMap { $0.isEmpty ? nil : $0 }
    }

    /// `<notes dir>/2026-12-15 1000 Standup.md`: YAML header, the notes, then the transcript.
    static func writeMeetingFile(session: URL, notes: String, options: Options, model: String) throws -> URL {
        let meta = SessionMeta.load(session)
        let start = meta?.startedAt ?? sessionDate(session) ?? Date()
        let fmt = DateFormatter()
        fmt.dateFormat = "yyyy-MM-dd HHmm"
        let stamp = fmt.string(from: start)
        let safeTitle = title(of: notes).map(safeFileName).flatMap { $0.isEmpty ? nil : $0 } ?? "Meeting"

        let dir = notesDir
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let file = dir.appendingPathComponent("\(stamp) \(safeTitle).md")

        // Re-running overwrites: if an earlier run used a different title, remove that file.
        let pointer = session.appendingPathComponent("meeting-file.txt")
        let old = (try? String(contentsOf: pointer, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
        var notes = notes
        if let old, let before = try? String(contentsOfFile: old, encoding: .utf8) {
            // What was ticked off stays ticked.
            let mark = before.range(of: transcriptMark, options: .backwards)?.lowerBound ?? before.endIndex
            notes = Actions.carry(from: String(before[..<mark]), to: notes)
        }
        if let old, old != file.path, FileManager.default.fileExists(atPath: old) {
            try? FileManager.default.removeItem(atPath: old)
        }

        let iso = ISO8601DateFormatter()
        iso.timeZone = .current
        var header = ["---", "date: \(iso.string(from: start))"]
        if let stop = meta?.stoppedAt {
            header.append("duration_minutes: \(Int((stop.timeIntervalSince(start) / 60).rounded()))")
        }
        header += ["session: \"\(session.path)\"", "template: \(options.template)", "model: \(model)", "---"]
        let body = header.joined(separator: "\n") + "\n\n" + notes + "\n" + transcriptMark + "\n" + appended(session)
        try body.write(to: file, atomically: true, encoding: .utf8)
        try file.path.write(to: pointer, atomically: true, encoding: .utf8)
        return file
    }

    /// What comes between the notes and the transcript in a meeting file (and in crates/store).
    static let transcriptMark = "\n---\n\n## Transcript\n"

    /// The transcript as a meeting file has it, a line break kept after each line.
    private static func appended(_ session: URL) -> String {
        let transcript = (try? String(contentsOf: session.appendingPathComponent("transcript.txt"), encoding: .utf8)) ?? ""
        return transcript.trimmingCharacters(in: .whitespacesAndNewlines).split(separator: "\n").joined(separator: "  \n") + "\n"
    }

    /// Puts the session's transcript in its meeting file again, after the names in it
    /// changed. The notes, and any edits to them, stay as they are.
    static func updateTranscript(session: URL) {
        guard let path = try? String(contentsOf: session.appendingPathComponent("meeting-file.txt"), encoding: .utf8),
              let body = try? String(contentsOfFile: path, encoding: .utf8),
              let mark = body.range(of: transcriptMark, options: .backwards) else { return }
        do {
            try (body[..<mark.upperBound] + "\n" + appended(session)).write(toFile: path, atomically: true, encoding: .utf8)
        } catch {
            eprint("Can't update the transcript in the meeting file: \(error.localizedDescription)\n")
        }
    }

    /// Session folders are named `yyyy-MM-dd_HHmmss`.
    static func sessionDate(_ session: URL) -> Date? {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd_HHmmss"
        return f.date(from: session.lastPathComponent)
    }

    static func safeFileName(_ s: String) -> String {
        let banned = CharacterSet(charactersIn: "/\\:*?\"<>|#`").union(.controlCharacters)
        let cleaned = s.unicodeScalars.map { banned.contains($0) ? " " : String($0) }.joined()
        return cleaned.split(separator: " ").joined(separator: " ").prefix(80).trimmingCharacters(in: .whitespaces)
    }

    /// Drop a ```markdown … ``` wrapper if the model added one anyway.
    static func stripFences(_ s: String) -> String {
        var lines = s.components(separatedBy: "\n")
        guard lines.count >= 2, lines.first!.hasPrefix("```"), lines.last!.hasPrefix("```") else { return s }
        lines.removeFirst()
        lines.removeLast()
        return lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    // MARK: running claude

    static func findClaude() throws -> URL {
        let env = ProcessInfo.processInfo.environment
        if let p = env["MINUTELY_CLAUDE"] {
            guard FileManager.default.isExecutableFile(atPath: p) else { throw NotesError("MINUTELY_CLAUDE is set to \(p), which isn't an executable") }
            return URL(fileURLWithPath: p)
        }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let dirs = (env["PATH"] ?? "").split(separator: ":").map(String.init)
            + ["\(home)/.local/bin", "\(home)/.claude/local", "/opt/homebrew/bin", "/usr/local/bin"]
        for d in dirs {
            let p = (d as NSString).appendingPathComponent("claude")
            if FileManager.default.isExecutableFile(atPath: p) { return URL(fileURLWithPath: p) }
        }
        throw NotesError("Claude Code (`claude`) isn't installed or isn't on PATH. Install it from https://claude.com/claude-code, or set MINUTELY_CLAUDE to its path.")
    }

    struct Output { var status: Int32; var stdout: String; var stderr: String }

    static func run(_ exe: URL, _ args: [String], cwd: URL, stdin: URL?, timeout: TimeInterval,
                    name: String = "Claude Code") throws -> Output {
        let p = Process()
        p.executableURL = exe
        p.arguments = args
        p.currentDirectoryURL = cwd
        // Claude Code finds its login in the keychain by user; started with a bare
        // environment it would report "not logged in".
        var env = ProcessInfo.processInfo.environment
        for (k, v) in [("HOME", NSHomeDirectory()), ("USER", NSUserName()), ("LOGNAME", NSUserName())] where env[k, default: ""].isEmpty {
            env[k] = v
        }
        p.environment = env
        p.standardInput = try stdin.map { try FileHandle(forReadingFrom: $0) } ?? FileHandle.nullDevice
        let outPipe = Pipe(), errPipe = Pipe()
        p.standardOutput = outPipe
        p.standardError = errPipe
        try p.run()

        // Read both pipes on background threads so a full pipe can't stall the child.
        var outData = Data(), errData = Data()
        let group = DispatchGroup()
        for (pipe, isOut) in [(outPipe, true), (errPipe, false)] {
            group.enter()
            DispatchQueue.global().async {
                let d = pipe.fileHandleForReading.readDataToEndOfFile()
                if isOut { outData = d } else { errData = d }
                group.leave()
            }
        }
        let deadline = Date().addingTimeInterval(timeout)
        while p.isRunning, Date() < deadline { usleep(100_000) }
        if p.isRunning {
            p.terminate()
            usleep(2_000_000)
            if p.isRunning { kill(p.processIdentifier, SIGKILL) }
            throw NotesError("\(name) didn't finish within \(Int(timeout)) seconds and was stopped")
        }
        p.waitUntilExit()
        group.wait()
        return Output(status: p.terminationStatus,
                      stdout: String(decoding: outData, as: UTF8.self),
                      stderr: String(decoding: errData, as: UTF8.self))
    }

    static func status(_ s: String) { eprint("\(s)\n") }
}

struct NotesError: LocalizedError {
    let message: String
    /// Whether the `notes prompt` fallback would help. Not when the transcript or template is the problem.
    var fallbackHelps = true
    init(_ message: String, fallbackHelps: Bool = true) { self.message = message; self.fallbackHelps = fallbackHelps }
    var errorDescription: String? { message }
}
