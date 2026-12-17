import Foundation
import Testing
@testable import notes

/// What was ticked off stays ticked when the notes are written again. Everything here is made up.
@Suite struct ActionsTests {
    /// The items ticked after `new` replaces `old`.
    func ticked(_ old: [String], _ new: [String]) -> [String] {
        let notes = Actions.carry(from: old.joined(separator: "\n"), to: new.joined(separator: "\n"))
        return notes.components(separatedBy: "\n").filter { $0.contains("[x]") }
    }

    @Test func theSameTaskInOtherWords() {
        let new = ["# Planning", "- [ ] **Sam**: Send Jo the updated migration plan (Friday) [00:12:40]", "- [ ] **Sam**: Book the big room [00:20:00]"]
        #expect(ticked(["- [x] **Sam**: Send the migration plan to Jo [00:12:38]"], new)
            == ["- [x] **Sam**: Send Jo the updated migration plan (Friday) [00:12:40]"])
        // Without a timestamp, its words alone.
        #expect(ticked(["* [X] **sam:** Book the room"], new) == ["- [x] **Sam**: Book the big room [00:20:00]"])
    }

    @Test func nothingTickedChangesNothing() {
        let new = "# Planning\n\n- [ ] **Sam**: Send the plan [00:12:40]\n"
        #expect(Actions.carry(from: new, to: new) == new)
        #expect(Actions.carry(from: "", to: new) == new)
    }

    @Test func anotherTaskOrAnotherPersonsIsntTicked() {
        #expect(ticked(["- [x] **Sam**: Ring the supplier [00:12:40]"], ["- [ ] **Sam**: Send the plan [00:12:40]"]).isEmpty)
        #expect(ticked(["- [x] **Sam**: Review the plan [00:12:40]"], ["- [ ] **Priya**: Review the plan [00:12:40]"]).isEmpty)
    }

    @Test func aVoiceNamedSinceIsTheSameOwner() {
        #expect(ticked(["- [x] **Speaker 2**: Review the plan [00:12:40]"], ["- [ ] **Priya**: Review the plan [00:12:40]"]).count == 1)
        #expect(ticked(["- [x] **Sam and Zoë**: Review the plan"], ["- [ ] **Zoe**: Review the plan"]).count == 1)
    }

    @Test func eachTicksOneAtMostTheClosest() {
        let new = ["- [ ] **Sam**: Review the budget plan [00:30:00]", "- [ ] **Sam**: Review the hiring plan [00:12:40]"]
        #expect(ticked(["- [x] **Sam**: Review the hiring plan [00:12:40]"], new) == ["- [x] **Sam**: Review the hiring plan [00:12:40]"])
    }
}
