import Foundation
import Testing
@testable import notes

struct VoiceGuessesTests {
    let people = ["Tom Beck", "Priya Shah", "Ana Ruiz"]
    let lines = VoiceClues.lines("""
    [00:00:00] Me: Shall we start?
    [00:00:06] Speaker 1: Yes. Pria, how did it go?
    [00:00:12] Speaker 2: Well. Rosa helped.
    [00:00:18] Speaker 3: Good.
    """)

    func guess(_ voice: String, _ name: String?, _ confidence: VoiceGuesses.Guess.Confidence = .medium,
               _ basis: VoiceGuesses.Guess.Basis = .said) -> VoiceGuesses.Guess {
        .init(voice: voice, reason: "Because.", name: name, confidence: confidence, basis: basis)
    }
    func names(_ guesses: [VoiceGuesses.Guess], people: [String]? = nil, lines: [VoiceClues.Line]? = nil) -> [String: String] {
        VoiceGuesses.decide(guesses, lines: lines ?? self.lines, people: people ?? self.people, me: "Martin").mapValues(\.name)
    }

    @Test func mediumIsEnoughAndLowIsNot() {
        #expect(names([guess("Speaker 1", "Tom Beck", .medium, .fit), guess("Speaker 2", "Pria", .high), guess("Speaker 3", "Ana Ruiz", .low)])
            == ["Speaker 1": "Tom Beck", "Speaker 2": "Priya Shah"])
        #expect(names([guess("Speaker 1", nil), guess("Speaker 9", "Tom Beck"), guess("Me", "Tom Beck")]).isEmpty)
    }

    @Test func fittingIsNotEnoughWithMoreVoicesThanPeople() {
        let two = ["Tom Beck", "Priya Shah"]
        #expect(names([guess("Speaker 1", "Tom Beck", .high, .fit), guess("Speaker 2", "Priya Shah")], people: two) == ["Speaker 2": "Priya Shah"])
    }

    @Test func someoneNotInvitedNeedsASureGuessAndToBeNamed() {
        #expect(names([guess("Speaker 3", "Rosa", .high)]) == ["Speaker 3": "Rosa"])
        #expect(names([guess("Speaker 3", "Rosa", .medium)]).isEmpty)
        #expect(names([guess("Speaker 3", "Bruno", .high)]).isEmpty)
        #expect(names([guess("Speaker 2", "Rosa", .high)]).isEmpty) // said it, so isn't her
        #expect(names([guess("Speaker 3", "Martin", .high)]).isEmpty)
    }

    @Test func oneNameOnTwoVoices() {
        #expect(names([guess("Speaker 1", "Tom Beck"), guess("Speaker 2", "Tom Beck")]).isEmpty)
        #expect(names([guess("Speaker 1", "Tom Beck"), guess("Speaker 2", "Tom Beck", .high)]) == ["Speaker 2": "Tom Beck"])
    }

    @Test func aNameAlreadyOnAVoiceIsTaken() {
        let named = lines.map { l in var l = l; if l.label == "Speaker 3" { l.label = "Tom Beck" }; return l }
        #expect(names([guess("Speaker 1", "Tom Beck", .high), guess("Tom Beck", "Ana Ruiz", .high)], lines: named).isEmpty)
    }

    @Test func theSchemaIsJSON() throws { _ = try JSONSerialization.jsonObject(with: Data(VoiceGuesses.schema.utf8)) }

    // MARK: guesses in speakers.json

    func voices() -> Voices {
        var v = Voices(turns: [("a", 0, 20), ("b", 20, 40), ("c", 40, 60)], offset: 0, model: "m", tookSeconds: 1)
        v.set(["Speaker 1": ("Tom Beck", .guess, nil, "Runs it."), "Speaker 2": ("Priya Shah", .clues, ["x"], nil)])
        return v
    }

    @Test func confirmingMakesItYours() throws {
        var v = voices()
        try WhosWho.name(&v, [.init(id: 1, name: "Tom Beck")], people: people)
        #expect(v.voices[0].name == "Tom Beck" && v.voices[0].source == .you && v.voices[0].reason == nil)
    }

    @Test func aGuessIsCountedUntilConfirmed() throws {
        let segments = [Segment(start: 1, end: 5, speaker: "Others", text: "Hi"), Segment(start: 21, end: 25, speaker: "Others", text: "Yes"),
                        Segment(start: 41, end: 45, speaker: "Others", text: "No")]
        var v = voices()
        #expect(WhosWho.guessed(v, segments) == 1 && WhosWho.unnamed(v, segments) == 1)
        #expect(WhosWho.cards(v, segments, offset: nil)[0].reason == "Runs it.")
        try WhosWho.name(&v, [.init(id: 1)], people: people)
        #expect(WhosWho.guessed(v, segments) == 0 && WhosWho.unnamed(v, segments) == 1)
    }

    @Test func teamsOverrulesAGuess() {
        var v = voices()
        VoiceNames.apply(&v, timeline: nil, invited: people)
        #expect(v.voices[0].source == .guess && v.voices[1].source == .clues)
        v.voices[2].name = "Tom Beck"
        v.voices[2].source = .you
        VoiceNames.apply(&v, timeline: nil, invited: people)
        #expect(v.voices[0].name == nil && v.voices[0].reason == nil)
    }

    @Test func guessedAgainOnlyWhenWhatItRestsOnChanges() {
        var v = voices()
        let before = v.guessBasis(people)
        v.dropGuesses()
        #expect(v.voices[0].name == nil && v.voices[1].name == "Priya Shah" && v.guessBasis(people) == before)
        v.set(["Speaker 3": ("Ana Ruiz", .you, nil, nil)])
        #expect(v.guessBasis(people) != before)
    }

    @Test func aFailedGuessKeepsTheOldOnes() {
        let old = voices()
        var v = old
        v.dropGuesses()
        v.keepGuesses(from: old)
        #expect(v == old)
        v.dropGuesses()
        v.set(["Speaker 3": ("Tom Beck", .clues, ["y"], nil)])
        v.keepGuesses(from: old)
        #expect(v.voices[0].name == nil)
    }
}
