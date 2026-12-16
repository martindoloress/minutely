import Foundation
import Testing
@testable import notes

/// Names from what was said (milestone 6, step 5). Every name and line here is made up.
@Suite struct VoiceCluesTests {
    typealias Clue = VoiceClues.Clue
    static let people = ["Priya Shah", "Tom Beck", "Ana Ruiz"]

    /// One line per entry, a few seconds apart.
    func lines(_ said: [(String, String)]) -> [VoiceClues.Line] {
        said.enumerated().map { .init(time: String(format: "00:00:%02d", $0.offset), label: $0.element.0, text: $0.element.1) }
    }
    func intro(_ line: Int, _ name: String, _ quote: String) -> Clue { Clue(kind: .introduction, line: line, quote: quote, name: name) }
    func answer(_ line: Int, _ name: String, _ quote: String) -> Clue { Clue(kind: .answer, line: line, quote: quote, name: name) }
    func names(_ clues: [Clue], _ said: [(String, String)], people: [String] = people, me: String = "Martin") -> [String: String] {
        VoiceClues.decide(clues, lines: lines(said), people: people, me: me).mapValues(\.name)
    }

    static let twice: [(String, String)] = [
        ("Me", "Tom, can you get the quotes?"), ("Speaker 1", "Sure, by Friday."),
        ("Speaker 2", "Sounds good."), ("Speaker 2", "Tom, when does it renew?"), ("Speaker 1", "In March."),
    ]

    @Test func readsTheTranscript() {
        let l = VoiceClues.lines("[00:00:02] Me: Hi: all\n\nnot a line\n[00:00:05] Speaker 1: Hello\n[00:00:06] Others: Yes\n")
        #expect(l == [.init(time: "00:00:02", label: "Me", text: "Hi: all"), .init(time: "00:00:05", label: "Speaker 1", text: "Hello"),
                      .init(time: "00:00:06", label: "Others", text: "Yes")])
        #expect(VoiceClues.unnamed(l).isEmpty) // one voice
        #expect(VoiceClues.unnamed(lines([("Ana Ruiz", "x"), ("Speaker 2", "x")])) == ["Speaker 2"])
        #expect(VoiceClues.unnamed(lines([("Ana Ruiz", "x"), ("Tom Beck", "x")])).isEmpty)
    }

    @Test func anIntroductionIsEnough() {
        let said = [("Speaker 1", "Hi, Ana here from finance."), ("Speaker 2", "Hello.")]
        #expect(names([intro(1, "Ana", "Ana here from finance")], said) == ["Speaker 1": "Ana Ruiz"])
        #expect(names([intro(1, "Ana", "Ana here from finance")], said, people: []) == ["Speaker 1": "Ana"])
        let found = VoiceClues.decide([intro(1, "Ana", "Ana here")], lines: lines(said), people: [], me: "Martin")
        #expect(found["Speaker 1"]?.lines == ["[00:00:00] Speaker 1: Hi, Ana here from finance."])
    }

    @Test func answeringOnceIsNotEnoughButTwiceIs() {
        let first = answer(1, "Tom", "Tom, can you"), second = answer(4, "Tom", "Tom, when does")
        #expect(names([first], Self.twice).isEmpty)
        #expect(names([first, first], Self.twice).isEmpty) // the same exchange, twice
        #expect(names([first, second], Self.twice) == ["Speaker 1": "Tom Beck"])
    }

    @Test func twoQuestionsInARowAreOneExchange() {
        let said = [("Me", "Tom, are you there?"), ("Me", "Tom, can you get the quotes?"), ("Speaker 1", "Sure."), ("Speaker 2", "Good.")]
        #expect(names([answer(1, "Tom", "Tom, are you"), answer(2, "Tom", "Tom, can you")], said).isEmpty)
    }

    @Test func linesThatAreNotThereDoNotCount() {
        let said = [("Speaker 1", "Hi, Ana here from finance."), ("Speaker 2", "Hello.")]
        #expect(names([intro(9, "Ana", "Ana here")], said).isEmpty)
        #expect(names([intro(0, "Ana", "Ana here")], said).isEmpty)
        #expect(names([intro(2, "Ana", "Ana here")], said).isEmpty) // another line's words
        #expect(names([intro(1, "Ana", "I'm Ana from finance")], said).isEmpty) // not what it says
        #expect(names([intro(1, "Priya", "Ana here from finance")], said).isEmpty) // not the name it says
    }

    @Test func introducingSomeoneElse() {
        func intro(_ text: String) -> Bool { !names([self.intro(1, "Ana", text)], [("Speaker 1", text), ("Speaker 2", "Hello.")]).isEmpty }
        for own in ["I'm Ana", "Hi, this is Ana", "My name's Ana, hello", "Ana from finance here", "I am Ana"] { #expect(intro(own), "\(own)") }
        for other in ["I'm here with Ana from finance", "Is Ana here?", "This is Ana's idea", "Thanks Ana", "We have Ana here today"] { #expect(!intro(other), "\(other)") }
    }

    @Test func twoPeopleOnOneVoiceGiveNoName() {
        let said = Self.twice + [("Me", "Ana, is that fine?"), ("Speaker 1", "Yes.")]
        #expect(names([answer(1, "Tom", "Tom, can you"), answer(4, "Tom", "Tom, when"), answer(6, "Ana", "Ana, is that")], said).isEmpty)
    }

    @Test func oneNameOnTwoVoicesGoesToNeither() {
        let said = [("Speaker 1", "I'm Ana."), ("Speaker 2", "I'm Ana too."), ("Speaker 3", "I'm Tom.")]
        #expect(names([intro(1, "Ana", "I'm Ana"), intro(2, "Ana", "I'm Ana too"), intro(3, "Tom", "I'm Tom")], said) == ["Speaker 3": "Tom Beck"])
    }

    @Test func aNameAnotherVoiceHasIsTaken() {
        let said = [("Ana Ruiz", "Hello."), ("Speaker 2", "Ana here.")]
        #expect(names([intro(2, "Ana", "Ana here")], said).isEmpty)
        #expect(names([intro(2, "Ana", "Ana here")], said, people: []).isEmpty) // nor under a shorter name
    }

    @Test func nobodySpeaksToThemselves() {
        // The reply is under the voice that asked, so it says nothing about who that is…
        let said = [("Speaker 1", "Ana here from finance."), ("Speaker 1", "Tom, can you check?"), ("Speaker 1", "Yeah, will do."), ("Speaker 2", "Good.")]
        #expect(names([intro(1, "Ana", "Ana here"), answer(2, "Tom", "Tom, can you")], said) == ["Speaker 1": "Ana Ruiz"])
        // …but a voice that speaks to Tom isn't Tom.
        let mixed = Self.twice + [("Speaker 1", "Tom, what do you think?"), ("Me", "Good point.")]
        #expect(names([answer(1, "Tom", "Tom, can you"), answer(4, "Tom", "Tom, when"), answer(6, "Tom", "Tom, what")], mixed).isEmpty)
    }

    @Test func theReplyMustComeNext() {
        let said = [("Me", "Tom, can you get the quotes?"), ("Others", "Mm."), ("Speaker 1", "Sure."),
                    ("Others", "Tom, when does it renew?"), ("Speaker 1", "In March."), ("Speaker 2", "Good.")]
        #expect(names([answer(1, "Tom", "Tom, can you"), answer(4, "Tom", "Tom, when")], said).isEmpty)
    }

    @Test func notMyNameAndNotEveryone() {
        let said = [("Speaker 1", "I'm Martin."), ("Speaker 2", "I'm team lead.")]
        #expect(names([intro(1, "Martin", "I'm Martin"), intro(2, "team", "I'm team lead")], said).isEmpty)
    }

    @Test func whoANameIs() {
        func name(_ said: String, _ people: [String]) -> String? { VoiceClues.resolve(said, people).name }
        #expect(name("Pria", Self.people) == "Priya Shah")
        #expect(name("Shawn", ["Sean Hale"]) == "Sean Hale")
        #expect(name("jose", ["José Núñez"]) == "José Núñez")
        #expect(name("Maria", ["Marta Reyes"]) == "Maria") // someone else
        #expect(name("Leo", ["Lea Moss"]) == "Leo")
        #expect(name("Sam", ["Sam Ito", "Sam Cole"]) == nil)
        #expect(name("Sam Cole", ["Sam Ito", "Sam Cole"]) == "Sam Cole")
        #expect(name("Shawn", ["Sean Hale", "Shaun Pike"]) == nil)
    }

    @Test func readsTheReply() throws {
        let ok: [String: Any] = ["clues": [["kind": "answer", "line": 3, "quote": "Tom, can", "name": "Tom"]]]
        #expect(try VoiceClues.parse(ok) == [answer(3, "Tom", "Tom, can")])
        #expect(throws: (any Error).self) { try VoiceClues.parse(["clues": [["kind": "hunch", "line": 3, "quote": "", "name": ""]]]) }
    }

    @Test func theSchemaIsJSON() throws { _ = try JSONSerialization.jsonObject(with: Data(VoiceClues.schema.utf8)) }

    @Test func peopleAreSpelledAsInvited() {
        #expect(VoiceClues.people(invited: ["Priya Shah"], teams: ["Shah, Priya (Guest)", "Room 4"]) == ["Priya Shah", "Room 4"])
    }

    @Test func namesAgainKeepsCluesUnlessTeamsSaysOtherwise() {
        var v = Voices(turns: [("a", 0, 10), ("b", 20, 30)], offset: 0, model: "m", tookSeconds: 1)
        v.voices[0].name = "Ana Ruiz"
        v.voices[0].source = .clues
        v.voices[0].clues = ["[00:00:00] Speaker 1: Ana here."]
        var same = v
        VoiceNames.apply(&same, timeline: nil, invited: [])
        #expect(same == v)

        func lit(_ name: String, _ from: Double, _ to: Double) -> VoiceNames.Timeline {
            VoiceNames.Timeline([.init(t: 0, readable: true), .init(t: 0, tile: name, speaking: false), .init(t: from, tile: name, speaking: true),
                                 .init(t: to, tile: name, speaking: false), .init(t: 40, readable: false, why: "stopped")])
        }
        var other = v
        VoiceNames.apply(&other, timeline: lit("Tom Beck", 0.6, 11.5), invited: [])
        #expect(other.voices[0].name == "Tom Beck" && other.voices[0].source == .teams && other.voices[0].clues == nil)
        var moved = v
        VoiceNames.apply(&moved, timeline: lit("Ana Ruiz", 20.6, 31.5), invited: [])
        #expect(moved.voices.map(\.name) == [nil, "Ana Ruiz"])
    }
}
