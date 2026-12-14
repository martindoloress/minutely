import AVFoundation
import CoreAudio
import Foundation

/// Records what other apps play, using a Core Audio process tap (macOS 14.4+).
/// Flow (after AudioCap): CATapDescription → process tap → private aggregate
/// device that contains the tap → IO proc → TrackWriter.
final class SystemTap {
    /// nil = global tap (everything except us); otherwise the process objects to tap.
    private let processes: [AudioObjectID]?
    private var tapID = AudioObjectID(kAudioObjectUnknown)
    private var aggregateID = AudioObjectID(kAudioObjectUnknown)
    private var procID: AudioDeviceIOProcID?
    private let queue = DispatchQueue(label: "minutely.system-tap", qos: .userInitiated)

    init(processes: [AudioObjectID]?) {
        self.processes = processes
    }

    func start(writer: TrackWriter) throws {
        let desc: CATapDescription
        if let processes {
            desc = CATapDescription(stereoMixdownOfProcesses: processes)
        } else {
            let me = (try? AudioObjectID.processObject(for: getpid())).map { [$0] } ?? []
            desc = CATapDescription(stereoGlobalTapButExcludeProcesses: me)
        }
        desc.uuid = UUID()
        desc.name = "Minutely"
        desc.isPrivate = true
        desc.muteBehavior = .unmuted

        try check(AudioHardwareCreateProcessTap(desc, &tapID), "AudioHardwareCreateProcessTap")

        let outputUID = try AudioObjectID.defaultOutputDevice().readString(kAudioDevicePropertyDeviceUID)
        let aggregate: [String: Any] = [
            kAudioAggregateDeviceNameKey: "Minutely Tap",
            kAudioAggregateDeviceUIDKey: UUID().uuidString,
            kAudioAggregateDeviceMainSubDeviceKey: outputUID,
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceIsStackedKey: false,
            kAudioAggregateDeviceTapAutoStartKey: true,
            kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: outputUID]],
            kAudioAggregateDeviceTapListKey: [[
                kAudioSubTapDriftCompensationKey: true,
                kAudioSubTapUIDKey: desc.uuid.uuidString,
            ]],
        ]
        try check(AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &aggregateID),
                  "AudioHardwareCreateAggregateDevice")

        var asbd = try tapID.read(kAudioTapPropertyFormat, default: AudioStreamBasicDescription())
        guard let format = AVAudioFormat(streamDescription: &asbd) else {
            throw CoreAudioError(what: "tap format \(asbd)", status: -1)
        }
        log("others: tap format \(format)")

        try check(AudioDeviceCreateIOProcIDWithBlock(&procID, aggregateID, queue) { _, input, inputTime, _, _ in
            // The aggregate's input list holds the output device's own input
            // streams first (e.g. a 1-ch mic on a headset or display), then the
            // tap. Take the last buffer that matches the tap's interleaved format.
            // Copy it: the data is only valid during this callback.
            let src = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            guard asbd.mBytesPerFrame > 0,
                  let tapBuf = src.last(where: { $0.mNumberChannels == asbd.mChannelsPerFrame }),
                  let from = tapBuf.mData else { return }
            let frames = tapBuf.mDataByteSize / asbd.mBytesPerFrame
            guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames),
                  let to = buffer.mutableAudioBufferList.pointee.mBuffers.mData else { return }
            memcpy(to, from, Int(frames * asbd.mBytesPerFrame))
            buffer.frameLength = frames
            writer.write(buffer, hostTime: inputTime.pointee.mHostTime)
        }, "AudioDeviceCreateIOProcIDWithBlock")
        try check(AudioDeviceStart(aggregateID, procID), "AudioDeviceStart")
    }

    func stop() {
        if aggregateID != kAudioObjectUnknown {
            AudioDeviceStop(aggregateID, procID)
            if let procID { AudioDeviceDestroyIOProcID(aggregateID, procID) }
            AudioHardwareDestroyAggregateDevice(aggregateID)
            aggregateID = AudioObjectID(kAudioObjectUnknown)
        }
        if tapID != kAudioObjectUnknown {
            AudioHardwareDestroyProcessTap(tapID)
            tapID = AudioObjectID(kAudioObjectUnknown)
        }
        // Drain any IO block already queued.
        queue.sync {}
    }
}

extension AudioObjectID {
    static func processObject(for pid: pid_t) throws -> AudioObjectID {
        var addr = address(kAudioHardwarePropertyTranslatePIDToProcessObject)
        var pid = pid
        var out = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        try check(AudioObjectGetPropertyData(AudioObjectID.system, &addr, UInt32(MemoryLayout<pid_t>.size), &pid, &size, &out),
                  "translate pid \(pid)")
        guard out != kAudioObjectUnknown else { throw CoreAudioError(what: "no audio object for pid \(pid)", status: -1) }
        return out
    }
}
