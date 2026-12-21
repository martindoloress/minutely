import Foundation
import Testing
@testable import notes

/// Canned connector replies, shaped like what Claude returned on 2026-12-15 (see
/// CalendarLookup's header). Names and addresses are made up.
@Suite struct CalendarTests {
    static let sydney = TimeZone(identifier: "Australia/Sydney")!
    static var cal: Calendar { var c = Calendar(identifier: .gregorian); c.timeZone = sydney; return c }
    /// 2026-12-15 at hh:mm in Sydney (AEDT, +11:00).
    static func t(_ hh: Int, _ mm: Int, day: Int = 15) -> Date {
        cal.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hh, minute: mm))!
    }
    static let after = t(0, 0), before = t(0, 0, day: 16)

    static func event(_ subject: String, _ start: String, _ end: String,
                      zone: String = "AUS Eastern Standard Time", allDay: Bool = false, cancelled: Bool = false,
                      response: String? = "accepted", location: String? = "Microsoft Teams Meeting",
                      teamsLink: Bool = true, organizer: String? = #"{"name": "Avery Stone", "address": "avery.stone@example.com"}"#,
                      attendees: String = #"[{"name": "Avery Stone", "address": "avery.stone@example.com"}, {"name": "Sam Me", "address": "Sam.Me@example.com"}]"#) -> String {
        """
        {"subject": "\(subject)", "start": {"dateTime": "2026-12-15T\(start):00.0000000", "timeZone": "\(zone)"},
         "end": {"dateTime": "2026-12-15T\(end):00.0000000", "timeZone": "\(zone)"},
         "organizer": \(organizer ?? "null"), "attendees": \(attendees), "isAllDay": \(allDay), "isCancelled": \(cancelled),
         "response": \(response.map { "\"\($0)\"" } ?? "null"), "location": \(location.map { "\"\($0)\"" } ?? "null"),
         "teamsLink": \(teamsLink)}
        """
    }

    static func reply(_ events: String...) -> String {
        #"{"me": "sam.me@example.com", "events": ["# + events.joined(separator: ",") + "]}"
    }

    static func parse(_ reply: String) throws -> [CalendarLookup.Event] {
        try CalendarLookup.parse(reply: reply, after: after, before: before)
    }

    // MARK: parsing

    @Test func readsWindowsZoneTimes() throws {
        let events = try Self.parse(Self.reply(Self.event("Standup", "09:30", "09:45")))
        #expect(events.count == 1)
        #expect(events[0].start == Self.t(9, 30))
        #expect(events[0].end == Self.t(9, 45))
    }

    @Test func readsUTCWithZ() throws {
        let e = #"{"subject": "Late", "start": {"dateTime": "2026-12-15T03:30:00Z", "timeZone": "UTC"}, "end": {"dateTime": "2026-12-15T04:00:00Z", "timeZone": "UTC"}, "organizer": null, "attendees": [], "isAllDay": false, "isCancelled": false, "response": null, "location": null, "teamsLink": false}"#
        let events = try Self.parse(Self.reply(e))
        #expect(events[0].start == Self.t(14, 30))
    }

    @Test func readsIANAZone() throws {
        let events = try Self.parse(Self.reply(Self.event("Call", "10:00", "10:30", zone: "Australia/Sydney")))
        #expect(events[0].start == Self.t(10, 0))
    }

    @Test func dropsYouAndDuplicatesFromAttendees() throws {
        let events = try Self.parse(Self.reply(Self.event("1:1", "10:00", "10:30")))
        #expect(events[0].attendees == [.init(name: "Avery Stone", address: "avery.stone@example.com")])
    }

    @Test func organizerCountsWhenNotInAttendees() throws {
        // As the organizer you're not in the attendees; as an invitee, the organizer may not be either.
        let events = try Self.parse(Self.reply(Self.event("Review", "10:00", "10:30",
            attendees: #"[{"name": "Jo Park", "address": "jo.park@example.com"}]"#)))
        #expect(events[0].attendees.map(\.name) == ["Avery Stone", "Jo Park"])
    }

    @Test func nullAttendeesAndOrganizer() throws {
        let events = try Self.parse(Self.reply(Self.event("Reminder", "09:00", "09:15", location: nil, teamsLink: false,
                                                          organizer: nil, attendees: "[]")))
        #expect(events[0].attendees.isEmpty)
        #expect(events[0].organizer == nil)
        #expect(!events[0].teams)
    }

    /// Outlook sends null for what wasn't filled in; it mustn't cost the day's other events.
    @Test func anUntitledEventKeepsTheRest() throws {
        let untitled = Self.event("x", "09:00", "09:30", location: nil, teamsLink: false, attendees: "null")
            .replacingOccurrences(of: #""subject": "x""#, with: #""subject": null"#)
        let events = try Self.parse(Self.reply(untitled, Self.event(" ", "09:30", "09:45"), Self.event("Standup", "10:00", "10:15")))
        #expect(events.map(\.title) == ["(no title)", "(no title)", "Standup"])
        #expect(events[0].start == Self.t(9, 0))
    }

    @Test func aGuestWithoutANameIsKept() throws {
        let events = try Self.parse(Self.reply(Self.event("Review", "10:00", "10:30",
            attendees: #"[{"name": null, "address": "guest@example.com"}, {"name": "No Address", "address": null}]"#)))
        #expect(events[0].attendees.map(\.address) == ["avery.stone@example.com", "guest@example.com"])
        #expect(events[0].attendees[1].name == "")
    }

    @Test func teamsFromLocationOrLink() throws {
        let events = try Self.parse(Self.reply(
            Self.event("Location only", "09:00", "09:30", teamsLink: false),
            Self.event("Link only", "10:00", "10:30", location: "Room 4"),
            Self.event("Neither", "11:00", "11:30", location: "Cafe", teamsLink: false)))
        #expect(events.map(\.teams) == [true, true, false])
    }

    @Test func extraTextAroundJSON() throws {
        let events = try Self.parse("Here are your events:\n```json\n" + Self.reply(Self.event("Standup", "09:30", "09:45")) + "\n```\nDone.")
        #expect(events.count == 1)
    }

    @Test func emptyDay() throws {
        #expect(try Self.parse(Self.reply()).isEmpty)
    }

    @Test func rejectsBadJSON() {
        #expect(throws: NotesError.self) { try Self.parse("I couldn't find the calendar tool.") }
        #expect(throws: NotesError.self) { try Self.parse(#"{"me": "sam.me@example.com", "events": [{"subject": "x"}]}"#) }
        #expect(throws: NotesError.self) { try Self.parse(#"{"events": []}"#) }
        #expect(throws: NotesError.self) { try Self.parse(#"{"me": "nobody", "events": []}"#) }
    }

    @Test func rejectsWrongTypes() {
        let e = Self.event("Standup", "09:30", "09:45").replacingOccurrences(of: #""isAllDay": false"#, with: #""isAllDay": "no""#)
        #expect(throws: NotesError.self) { try Self.parse(Self.reply(e)) }
    }

    @Test func rejectsUnreadableTimes() {
        #expect(throws: NotesError.self) { try Self.parse(Self.reply(Self.event("x", "9.30", "09:45"))) }
        #expect(throws: NotesError.self) { try Self.parse(Self.reply(Self.event("x", "09:30", "09:45", zone: "Mars Standard Time"))) }
        #expect(throws: NotesError.self) { try Self.parse(Self.reply(Self.event("x", "10:00", "09:00"))) }
    }

    @Test func rejectsTimesOutsideTheWindow() {
        let tomorrow = Self.event("Tomorrow", "09:00", "09:30").replacingOccurrences(of: "2026-12-15", with: "2026-12-17")
        // One bad event rejects the whole reply, good ones included.
        #expect(throws: NotesError.self) { try Self.parse(Self.reply(Self.event("Today", "09:00", "09:30"), tomorrow)) }
    }

    @Test func acceptsAnEventStillOnAtTheWindowStart() throws {
        let overnight = Self.event("Overnight", "23:00", "23:30").replacingOccurrences(of: #""dateTime": "2026-12-15T23:00"#, with: #""dateTime": "2026-12-14T23:00"#)
            .replacingOccurrences(of: "2026-12-15T23:30", with: "2026-12-15T00:30")
        #expect(try Self.parse(Self.reply(overnight)).count == 1)
    }

    /// The connector returns yesterday's all-day event, ending at midnight, for today.
    @Test func acceptsAnEventEndingAtTheWindowStart() throws {
        let yesterday = Self.event("Leave", "00:00", "23:59", allDay: true)
            .replacingOccurrences(of: "2026-12-15T00:00", with: "2026-12-14T00:00")
            .replacingOccurrences(of: "2026-12-15T23:59", with: "2026-12-15T00:00")
        let events = try Self.parse(Self.reply(yesterday, Self.event("Standup", "09:30", "09:45")))
        #expect(events.count == 2)
        #expect(events[0].end == Self.after)
    }

    // MARK: picking

    static func ev(_ title: String, _ start: Date, _ end: Date, teams: Bool = true, allDay: Bool = false,
                   cancelled: Bool = false, declined: Bool = false) -> CalendarLookup.Event {
        .init(title: title, start: start, end: end, organizer: nil, attendees: [], teams: teams,
              allDay: allDay, cancelled: cancelled, declined: declined)
    }

    @Test func picksTheMeetingOnNow() {
        let events = [Self.ev("A", Self.t(9, 0), Self.t(9, 30)), Self.ev("B", Self.t(10, 0), Self.t(10, 30))]
        #expect(CalendarLookup.pick(events, at: Self.t(10, 5)).index == 1)
    }

    @Test func picksOneStartingWithinTenMinutes() {
        let events = [Self.ev("A", Self.t(10, 0), Self.t(10, 30))]
        #expect(CalendarLookup.pick(events, at: Self.t(9, 52)).index == 0)
        #expect(CalendarLookup.pick(events, at: Self.t(9, 49)).index == nil)
        #expect(CalendarLookup.pick(events, at: Self.t(10, 30)).index == nil) // over
    }

    @Test func overlappingPrefersTheClosestStart() {
        // A runs long; B has just started.
        let events = [Self.ev("A", Self.t(9, 0), Self.t(11, 0)), Self.ev("B", Self.t(10, 0), Self.t(10, 30))]
        let p = CalendarLookup.pick(events, at: Self.t(10, 2))
        #expect(p.index == 1)
        #expect(p.candidates == [1, 0])
    }

    @Test func teamsComesFirst() {
        let events = [Self.ev("Room", Self.t(10, 0), Self.t(10, 30), teams: false),
                      Self.ev("Teams", Self.t(9, 30), Self.t(11, 0))]
        #expect(CalendarLookup.pick(events, at: Self.t(10, 0)).index == 1)
    }

    @Test func skipsCancelledDeclinedAndAllDay() {
        let events = [Self.ev("Leave", Self.t(0, 0), Self.t(0, 0, day: 16), allDay: true),
                      Self.ev("Cancelled", Self.t(10, 0), Self.t(10, 30), cancelled: true),
                      Self.ev("Declined", Self.t(10, 0), Self.t(10, 30), declined: true)]
        let p = CalendarLookup.pick(events, at: Self.t(10, 5))
        #expect(p == .init(index: nil, candidates: [], ambiguous: false))
        #expect(events.map(\.skipReason) == ["all day", "cancelled", "declined"])
    }

    @Test func aDayLongEventIsNeverPickedButIsOffered() {
        // 00:00 to 23:59 with a Teams link, not marked all day: a block of the day.
        let events = [Self.ev("Block", Self.t(0, 0), Self.t(23, 59)), Self.ev("Earlier", Self.t(11, 30), Self.t(12, 0))]
        let p = CalendarLookup.pick(events, at: Self.t(12, 23))
        #expect(p == .init(index: nil, candidates: [], ambiguous: false))
        #expect(CalendarLookup.choices(events, at: Self.t(12, 23)) == [1, 0]) // closest start first
        // Just under 12 hours is still a meeting.
        let long = [Self.ev("Workshop", Self.t(8, 0), Self.t(19, 59))]
        #expect(CalendarLookup.pick(long, at: Self.t(12, 0)).index == 0)
    }

    // MARK: checking the pick

    @Test func anyoneInvitedMatchesNamesAsTeamsAndTheInviteSpellThem() {
        let invited = ["Shah, Priya", "Sam Ito (Guest)"]
        #expect(CalendarLookup.anyoneInvited(onCall: ["Priya Shah"], invited: invited) == true)
        #expect(CalendarLookup.anyoneInvited(onCall: ["Ana Ruiz", "Sam Ito"], invited: invited) == true)
        #expect(CalendarLookup.anyoneInvited(onCall: ["Priya K. Shah"], invited: invited) == true)
        #expect(CalendarLookup.anyoneInvited(onCall: ["Ana Ruiz"], invited: invited) == false)
        // A first name alone isn't the same person.
        #expect(CalendarLookup.anyoneInvited(onCall: ["Priya"], invited: invited) == false)
        // Nothing to go on.
        #expect(CalendarLookup.anyoneInvited(onCall: [], invited: invited) == nil)
        #expect(CalendarLookup.anyoneInvited(onCall: ["Ana Ruiz"], invited: []) == nil)
    }

    static func doc(pickedBy: String, organizer: String = "Avery Stone", attendees: [String] = ["Jo Park"]) -> [String: Any] {
        let event: [String: Any] = ["title": "Planning", "organizer": ["name": organizer, "address": "a@example.com"],
                                    "attendees": attendees.map { ["name": $0, "address": "x@example.com"] }]
        return ["version": 1, "event": event, "picked_by": pickedBy, "ambiguous": false, "choices": [event]]
    }

    @Test func aCallWithNobodyInvitedLosesTheCalendarsPick() throws {
        let updated = try #require(CalendarLookup.checked(Self.doc(pickedBy: "calendar"), onCall: ["Ana Ruiz"]))
        #expect(updated["event"] is NSNull)
        #expect(updated["picked_by"] as? String == "check")
        #expect((updated["choices"] as? [Any])?.count == 1)
        #expect(Notes.meeting(document: updated) == nil)
    }

    @Test func theCalendarsPickStaysWhenSomeoneInvitedIsThere() {
        #expect(CalendarLookup.checked(Self.doc(pickedBy: "calendar"), onCall: ["Ana Ruiz", "Jo Park"]) == nil)
        // The organizer counts.
        #expect(CalendarLookup.checked(Self.doc(pickedBy: "calendar"), onCall: ["Avery Stone"]) == nil)
        // No names from Teams: nothing to go on.
        #expect(CalendarLookup.checked(Self.doc(pickedBy: "calendar"), onCall: []) == nil)
    }

    @Test func aMeetingYouPickedIsNeverTakenOff() {
        #expect(CalendarLookup.checked(Self.doc(pickedBy: "you"), onCall: ["Ana Ruiz"]) == nil)
    }

    @Test func aTieAsks() {
        let events = [Self.ev("A", Self.t(10, 0), Self.t(10, 30)), Self.ev("B", Self.t(10, 0), Self.t(11, 0))]
        let p = CalendarLookup.pick(events, at: Self.t(10, 1))
        #expect(p.index == nil)
        #expect(p.ambiguous)
        #expect(p.candidates == [0, 1])
    }

    // MARK: a recording's event

    @Test func choicesAreCandidatesThenNearbyEvents() {
        let events = [Self.ev("Early", Self.t(8, 0), Self.t(8, 30)),          // ended over an hour before
                      Self.ev("Before", Self.t(9, 0), Self.t(9, 45)),         // ended 20 minutes before
                      Self.ev("Now", Self.t(10, 0), Self.t(10, 30)),
                      Self.ev("Cancelled", Self.t(10, 0), Self.t(10, 30), cancelled: true),
                      Self.ev("Next", Self.t(10, 30), Self.t(11, 0)),
                      Self.ev("Late", Self.t(12, 0), Self.t(12, 30))]         // starts over an hour after
        #expect(CalendarLookup.choices(events, at: Self.t(10, 5)) == [2, 4, 1])
    }

    @Test func rankedIsCandidatesThenEverythingElseByCloseness() {
        let events = [Self.ev("Early", Self.t(8, 0), Self.t(8, 30)),
                      Self.ev("Now", Self.t(10, 0), Self.t(10, 30)),
                      Self.ev("Cancelled", Self.t(10, 0), Self.t(10, 30), cancelled: true),
                      Self.ev("Late", Self.t(12, 0), Self.t(12, 30))]
        #expect(CalendarLookup.ranked(events, at: Self.t(10, 5)) == [1, 3, 0])
    }

    @Test func documentHasThePickAndHowItWasPicked() throws {
        let events = [Self.ev("Now", Self.t(10, 0), Self.t(10, 30)), Self.ev("Next", Self.t(10, 30), Self.t(11, 0))]
        let d = CalendarLookup.document(events: events, at: Self.t(10, 5))
        #expect((d["event"] as? [String: Any])?["title"] as? String == "Now")
        #expect(d["picked_by"] as? String == "calendar")
        #expect(d["ambiguous"] as? Bool == false)
        #expect((d["choices"] as? [[String: Any]])?.compactMap { $0["title"] as? String } == ["Now", "Next"])
        #expect(d["error"] == nil)
        // It goes through JSON (event.json).
        _ = try JSONSerialization.data(withJSONObject: d)
    }

    @Test func documentWithNoMeetingOrATie() {
        let none = CalendarLookup.document(events: [], at: Self.t(10, 5))
        #expect(none["event"] is NSNull)
        #expect(none["picked_by"] is NSNull)
        let tie = CalendarLookup.document(events: [Self.ev("A", Self.t(10, 0), Self.t(10, 30)),
                                                   Self.ev("B", Self.t(10, 0), Self.t(11, 0))], at: Self.t(10, 1))
        #expect(tie["event"] is NSNull)
        #expect(tie["ambiguous"] as? Bool == true)
        #expect((tie["choices"] as? [Any])?.count == 2)
        let failed = CalendarLookup.document(error: "no network", at: Self.t(10, 5))
        #expect(failed["error"] as? String == "no network")
        #expect((failed["choices"] as? [Any])?.isEmpty == true)
    }

    // MARK: the window

    @Test func queryRangeIsWholeDays() {
        let (a, b) = CalendarLookup.queryRange(from: Self.t(10, 0), to: Self.t(10, 10), calendar: Self.cal)
        #expect(a == Self.t(0, 0))
        #expect(b == Self.t(0, 0, day: 16))
        let (_, b2) = CalendarLookup.queryRange(from: Self.t(0, 0), to: Self.t(0, 0, day: 16), calendar: Self.cal)
        #expect(b2 == Self.t(0, 0, day: 16))
    }
}
