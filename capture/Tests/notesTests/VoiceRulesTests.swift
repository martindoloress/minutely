import Testing
@testable import notes

/// The notes prompt for a transcript sorted by voice (docs/milestone-6.md step 6).
/// Names are made up.
@Suite struct VoiceRulesTests {
    @Test func voicesAreTheLabelsOtherThanMeAndOthers() {
        let t = """
        [00:00:01] Me: Hi.
        [00:00:03] Priya Shah: Morning.
        [00:00:05] Speaker 2: Hello.
        [00:00:07] Others: Mm.
        [00:00:09] Priya Shah: So: the plan.
        not a transcript line: ignored
        """
        #expect(Notes.voices(transcript: t) == ["Priya Shah", "Speaker 2"])
        #expect(Notes.voices(transcript: "[00:00:01] Me: Hi.\n[00:00:02] Others: Hi.") == [])
    }

    @Test func unnamedVoicesAreSpeakerN() {
        #expect(Notes.isUnnamedVoice("Speaker 1"))
        #expect(Notes.isUnnamedVoice("Speaker 12"))
        #expect(!Notes.isUnnamedVoice("Speaker"))
        #expect(!Notes.isUnnamedVoice("Speaker 1 Room"))
        #expect(!Notes.isUnnamedVoice("Sam Ito"))
    }

    @Test func withoutVoicesTheRulesAreAsBefore() {
        #expect(Notes.rules() == Notes.rules(voices: []))
        #expect(Notes.rules().contains("everyone else on the call mixed together"))
        #expect(!Notes.rules().contains("sorted by voice"))
    }

    @Test func voicesChangeHowTheTranscriptIsRead() {
        let rules = Notes.rules(voices: ["Priya Shah", "Speaker 2"])
        #expect(rules.contains("sorted by voice"))
        #expect(rules.contains("(here: Priya Shah) is that person's"))
        #expect(rules.contains(#"Never write a voice label like "Speaker 2" anywhere in the notes"#))
        #expect(rules.contains("use the name that labels the line"))
        #expect(rules.contains("one that labels a voice or one said in the transcript"))
        #expect(!rules.contains("mixed together"))
        #expect(rules.contains("lines stay unnamed, with two exceptions"))
        #expect(!Notes.rules().contains("stay unnamed"))
    }

    @Test func onlyUnnamedVoicesListNoNames() {
        let rules = Notes.rules(voices: ["Speaker 1", "Speaker 2"])
        #expect(!rules.contains("(here:"))
        #expect(!rules.contains("use the name that labels the line"))
    }

    @Test func aOneToOneWithVoicesIsReadAsAGroupCall() {
        let m = Notes.Meeting(title: "Avery 1:1", organizer: nil, invited: ["Avery Stone"])
        let rules = Notes.rules(meeting: m, voices: ["Avery Stone", "Speaker 2"])
        #expect(!rules.contains("This is a 1:1"))
        #expect(rules.contains("Its invite list is who was invited"))
        #expect(rules.contains("one that labels a voice, one in the invite list"))
        // One voice and no name stays "Others", so the 1:1 rule still applies.
        #expect(Notes.rules(meeting: m).contains("This is a 1:1"))
    }
}
