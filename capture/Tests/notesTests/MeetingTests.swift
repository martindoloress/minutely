import Foundation
import Testing
@testable import notes

/// The calendar meeting in the notes prompt (docs/milestone-5.md step 3).
/// Names and addresses are made up.
@Suite struct MeetingTests {
    static func doc(title: String = "Billing sync", organizer: String? = "Avery Stone",
                    attendees: [(String, String)] = [("Avery Stone", "avery@example.com")]) -> [String: Any] {
        func person(_ n: String, _ a: String) -> [String: Any] { ["name": n, "address": a] }
        return ["version": 1, "picked_by": "calendar", "event": [
            "title": title,
            "organizer": organizer.map { person($0, "x@example.com") } ?? NSNull(),
            "attendees": attendees.map(person),
        ] as [String: Any]]
    }

    @Test func readsTitleAndNamesNotAddresses() throws {
        let m = try #require(Notes.meeting(document: Self.doc(attendees: [("Avery Stone", "avery@example.com"),
                                                                           ("Priya  Raman", "priya@example.com")])))
        #expect(m.title == "Billing sync")
        #expect(m.organizer == "Avery Stone")
        #expect(m.invited == ["Avery Stone", "Priya Raman"])
        #expect(m.onlyOther == nil)
        #expect(!m.block.contains("@"))
        #expect(m.block.contains("Invited, apart from me: Avery Stone; Priya Raman"))
    }

    @Test func noEventMeansNoMeeting() {
        var d = Self.doc()
        d["event"] = NSNull()
        #expect(Notes.meeting(document: d) == nil)
        #expect(Notes.meeting(document: Self.doc(title: "  ")) == nil)
        #expect(Notes.meeting(session: URL(fileURLWithPath: "/nonexistent")) == nil)
    }

    @Test func oneOtherPersonIsA1to1() {
        let m = Notes.meeting(document: Self.doc())
        #expect(m?.onlyOther == "Avery Stone")
        let rules = Notes.rules(meeting: m)
        #expect(rules.contains("This is a 1:1: Avery Stone is the only other person invited"))
        #expect(!rules.contains("only if it is said in the transcript"))
    }

    @Test func aNamelessInviteeIsNotA1to1() {
        let m = Notes.meeting(document: Self.doc(attendees: [("Avery Stone", "avery@example.com"), ("", "room@example.com")]))
        #expect(m?.onlyOther == nil)
        #expect(m?.unnamed == 1)
        #expect(m?.block.contains("1 more with no name given") == true)
        #expect(Notes.rules(meeting: m).contains("only when the transcript settles it"))
    }

    @Test func bigInvitesSendOnlyTitleAndOrganizer() {
        let people = (1...30).map { ("Person \($0)", "p\($0)@example.com") }
        let block = Notes.meeting(document: Self.doc(attendees: people))!.block
        #expect(block.contains("Title: Billing sync"))
        #expect(block.contains("Organizer: Avery Stone"))
        #expect(block.contains("30 people, too many to list"))
        #expect(!block.contains("Person 1"))
    }

    @Test func withoutAMeetingTheRulesAreUnchanged() {
        let rules = Notes.rules()
        #expect(rules.contains(#"Use another person's name only if it is said in the transcript"#))
        #expect(!rules.contains("invite"))
    }

    @Test func titledReplacesOrAddsTheHeading() {
        #expect(Notes.titled("# Claude's title\n\nGist.", "Billing sync") == "# Billing sync\n\nGist.")
        #expect(Notes.titled("Gist.\n\n## Topic", "Billing sync") == "# Billing sync\n\nGist.\n\n## Topic")
        #expect(Notes.titled("# Kept\n\nGist.", nil) == "# Kept\n\nGist.")
        // Only the first `# ` line; `## ` headings are left alone.
        #expect(Notes.titled("## Topic\n# One\n# Two", "T") == "## Topic\n# T\n# Two")
    }

    @Test func aRenameInTheAppBeatsTheEventTitle() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("heading-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let meeting = Notes.Meeting(title: "Billing sync", organizer: nil, invited: [])
        #expect(Notes.heading(session: dir, meeting: meeting) == "Billing sync")
        #expect(Notes.heading(session: dir, meeting: nil) == nil)
        try "  My   own name\n".write(to: dir.appendingPathComponent("title.txt"), atomically: true, encoding: .utf8)
        #expect(Notes.heading(session: dir, meeting: meeting) == "My own name")
        #expect(Notes.heading(session: dir, meeting: nil) == "My own name")
    }

    @Test func promptPutsTheMeetingBeforeTheTranscript() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("meeting-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try "[00:00:01] Me: Hi.\n".write(to: dir.appendingPathComponent("transcript.txt"), atomically: true, encoding: .utf8)
        try JSONSerialization.data(withJSONObject: Self.doc()).write(to: dir.appendingPathComponent("event.json"))
        setenv("MINUTELY_TEMPLATES", URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../templates").standardized.path, 1)
        let prompt = try Notes.prompt(session: dir, template: "default")
        let meeting = try #require(prompt.range(of: "<meeting>"))
        let transcript = try #require(prompt.range(of: "<transcript>"))
        #expect(meeting.lowerBound < transcript.lowerBound)
        #expect(!prompt.contains("avery@example.com"))
    }

    @Test func anUntitledEventDoesNotTitleTheNotes() {
        let meeting = Notes.Meeting(title: CalendarLookup.untitled, organizer: "Avery Stone", invited: ["Avery Stone"])
        #expect(Notes.heading(session: URL(fileURLWithPath: "/nonexistent"), meeting: meeting) == nil)
        #expect(!meeting.block.contains("Title:"))
        #expect(meeting.block.contains("Avery Stone"))
    }
}
