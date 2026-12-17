import Foundation
import Testing
@testable import notes

/// The parts of `notes dictate` that don't need a mic or whisper. Everything here is made up.
@Suite struct DictateTests {
    @Test func commands() {
        #expect(Dictate.parse("start") == .start)
        #expect(Dictate.parse(" STOP\n") == .stop)
        #expect(Dictate.parse("cancel") == .cancel)
        #expect(Dictate.parse("warm") == .warm)
        #expect(Dictate.parse("quit") == .quit)
        #expect(Dictate.parse("record") == nil)
        #expect(Dictate.parse("") == nil)
    }

    @Test func vocabularyReadsAsASentence() {
        #expect(Dictate.prompt(vocabulary: []) == nil)
        #expect(Dictate.prompt(vocabulary: [" ", ""]) == nil)
        #expect(Dictate.prompt(vocabulary: ["Altus"]) == "Names and terms: Altus.")
        #expect(Dictate.prompt(vocabulary: ["Altus", " Fortis ", "", "Priya Shah"])
            == "Names and terms: Altus, Fortis and Priya Shah.")
    }

    @Test func cleanText() {
        #expect(Dictate.clean(" Hey Sam,\n can you look at this?\n") == "Hey Sam, can you look at this?")
        #expect(Dictate.clean("[BLANK_AUDIO]") == "")
        #expect(Dictate.clean(" [MUSIC] Ship it on Friday. ") == "Ship it on Friday.")
        // Parentheses you said stay.
        #expect(Dictate.clean("Use the old build (the one from Tuesday).") == "Use the old build (the one from Tuesday).")
    }

    @Test func wavHeaderAndSamples() {
        let d = Dictate.wav([0, 1, -1, 2])
        #expect(d.count == 44 + 8)
        #expect(String(decoding: d[0..<4], as: UTF8.self) == "RIFF")
        #expect(String(decoding: d[8..<12], as: UTF8.self) == "WAVE")
        func u32(_ at: Int) -> UInt32 { d[at..<at + 4].enumerated().reduce(0) { $0 | UInt32($1.element) << (8 * $1.offset) } }
        func i16(_ at: Int) -> Int16 { Int16(bitPattern: UInt16(d[at]) | UInt16(d[at + 1]) << 8) }
        #expect(u32(4) == 36 + 8)
        #expect(u32(24) == 16_000)       // sample rate
        #expect(u32(40) == 8)            // data bytes
        #expect(i16(44) == 0)
        #expect(i16(46) == Int16.max)
        #expect(i16(48) == -Int16.max)
        #expect(i16(50) == Int16.max)    // clipped
    }

    @Test func multipartHasFieldsThenFile() {
        let body = String(decoding: Dictate.multipart(wav: Data("WAV".utf8), fields: [("temperature", "0"), ("prompt", "Names and terms: Altus.")], boundary: "b"), as: UTF8.self)
        #expect(body.hasPrefix("--b\r\nContent-Disposition: form-data; name=\"temperature\"\r\n\r\n0\r\n"))
        #expect(body.contains("name=\"prompt\"\r\n\r\nNames and terms: Altus.\r\n"))
        #expect(body.contains("name=\"file\"; filename=\"d.wav\"\r\nContent-Type: audio/wav\r\n\r\nWAV\r\n--b--\r\n"))
    }

    @Test func level() {
        #expect(Dictate.level(UnsafeBufferPointer(start: nil, count: 0)) == 0)
        let silence = [Float](repeating: 0, count: 100)
        #expect(silence.withUnsafeBufferPointer { Dictate.level($0) } == 0)
        let loud = [Float](repeating: 1, count: 100)
        #expect(loud.withUnsafeBufferPointer { Dictate.level($0) } == 1)
        let mid = [Float](repeating: 0.03, count: 100) // about -30 dBFS
        let l = mid.withUnsafeBufferPointer { Dictate.level($0) }
        #expect(l > 0.4 && l < 0.5)
    }

    @Test func aFreePort() {
        let p = WhisperServer.freePort()
        #expect(p != nil && p! > 1024)
    }
}
