import AudioToolbox
import AVFoundation
import Foundation
import Testing
@testable import notes

/// The call audio's sample rate and length (the 8 kHz headset bug of 2026-12-16).
@Suite struct RecorderTests {
    /// What the process tap claims, whatever the output device runs at.
    static let tap = AudioStreamBasicDescription(
        mSampleRate: 48_000, mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked, mBytesPerPacket: 8,
        mFramesPerPacket: 1, mBytesPerFrame: 8, mChannelsPerFrame: 2, mBitsPerChannel: 32, mReserved: 0)

    /// Writes `stretches` (device rate, seconds) in 512-frame buffers timed by the wall
    /// clock, labelled `label(rate)`. Returns the writer's drift and the WAV's length.
    func record(_ stretches: [(rate: Double, seconds: Double)], label: (Double) -> Double) throws -> (drift: Double, seconds: Double) {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).wav")
        defer { try? FileManager.default.removeItem(at: url) }
        let writer = try TrackWriter(name: "others", url: url)
        var nanos: Double = 1e12
        for (rate, seconds) in stretches {
            let format = try #require(SystemTap.format(tap: Self.tap, deviceRate: label(rate)))
            for _ in 0..<Int(seconds * rate / 512) {
                let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 512))
                buffer.frameLength = 512
                writer.write(buffer, hostTime: AudioConvertNanosToHostTime(UInt64(nanos)))
                nanos += 512 / rate * 1e9
            }
        }
        let drift = try #require(writer.clockDrift)
        writer.finish()
        let file = try AVAudioFile(forReading: url)
        return (drift, Double(file.length) / file.fileFormat.sampleRate)
    }

    @Test func formatTakesTheDeviceRateNotTheTaps() throws {
        let format = try #require(SystemTap.format(tap: Self.tap, deviceRate: 8_000))
        #expect(format.sampleRate == 8_000)
        #expect(format.channelCount == 2)
        #expect(SystemTap.format(tap: Self.tap, deviceRate: 0)?.sampleRate == 48_000) // unknown: the tap's
    }

    @Test func anEightKilohertzHeadsetKeepsItsLength() throws {
        let r = try record([(8_000, 30)]) { $0 }
        #expect(abs(r.drift) < 0.1)
        #expect(abs(r.seconds - 30) < 0.2)
    }

    @Test func aRateChangeMidCallKeepsItsLength() throws {
        let r = try record([(48_000, 10), (8_000, 10), (44_100, 10)]) { $0 }
        #expect(abs(r.drift) < 0.1)
        #expect(abs(r.seconds - 30) < 0.3)
    }

    @Test func aWrongRateShowsAsDrift() throws {
        let r = try record([(8_000, 30)]) { _ in 48_000 }
        #expect(abs(r.seconds - 5) < 0.2) // squashed to a sixth
        #expect(r.drift > Recorder.driftWarning)
    }
}
