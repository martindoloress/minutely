import AVFoundation
import CoreAudio
import Foundation

/// Records what other apps play, using a Core Audio process tap (macOS 14.4+).
/// Flow (after AudioCap): CATapDescription → process tap → private aggregate
/// device that contains the tap → IO proc → TrackWriter.
final class SystemTap {
    /// nil = global tap (everything except us); otherwise the process objects to tap.
    private(set) var processes: [AudioObjectID]?
    private var description: CATapDescription?
    private var tapID = AudioObjectID(kAudioObjectUnknown)
    private var aggregateID = AudioObjectID(kAudioObjectUnknown)
    private var procID: AudioDeviceIOProcID?
    private let queue = DispatchQueue(label: "minutely.system-tap", qos: .userInitiated)
    /// The tap's format at the aggregate device's real sample rate. Only used on `queue`.
    private var format: AVAudioFormat?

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
        description = desc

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

        let asbd = try tapID.read(kAudioTapPropertyFormat, default: AudioStreamBasicDescription())
        // Follow the rate when it changes (a headset switching to its call mode, say).
        // Listening starts before the first read, so no change falls in between.
        var rateAddress = address(kAudioDevicePropertyNominalSampleRate)
        let status = AudioObjectAddPropertyListenerBlock(aggregateID, &rateAddress, queue) { [weak self] _, _ in
            self?.updateFormat(tap: asbd)
        }
        if status != noErr { log("others: can't watch for sample rate changes (\(status))") }
        guard queue.sync(execute: { updateFormat(tap: asbd); return format != nil }) else {
            throw CoreAudioError(what: "tap format \(asbd)", status: -1)
        }

        try check(AudioDeviceCreateIOProcIDWithBlock(&procID, aggregateID, queue) { [weak self] _, input, inputTime, _, _ in
            // The aggregate's input list holds the output device's own input
            // streams first (e.g. a 1-ch mic on a headset or display), then the
            // tap. Take the last buffer that matches the tap's interleaved format.
            // Copy it: the data is only valid during this callback.
            let src = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            guard let format = self?.format, asbd.mBytesPerFrame > 0,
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

    /// Runs on `queue`, like the IO block, so a buffer never sees a half-made change.
    private func updateFormat(tap: AudioStreamBasicDescription) {
        guard aggregateID != kAudioObjectUnknown else { return } // stopped
        let rate = (try? aggregateID.read(kAudioDevicePropertyNominalSampleRate, default: Float64(0))) ?? 0
        guard let new = Self.format(tap: tap, deviceRate: rate), new != format else { return }
        format = new
        log("others: recording at \(Int(new.sampleRate)) Hz (the tap says \(Int(tap.mSampleRate))), \(new.channelCount) ch")
    }

    /// The format the IO proc's buffers really have. The tap always claims its own
    /// rate (48 kHz), but the buffers come at the aggregate device's, which is the
    /// output device's: 8 kHz for a headset in its call mode. Believing the tap
    /// squashed a whole call to a sixth of its length (2026-12-16).
    static func format(tap: AudioStreamBasicDescription, deviceRate: Double) -> AVAudioFormat? {
        var asbd = tap
        if deviceRate > 0 { asbd.mSampleRate = deviceRate }
        return AVAudioFormat(streamDescription: &asbd)
    }

    /// Taps these processes from now on, in place of the ones given at the start.
    /// Teams starts a new process when you join a call, so a recording started on
    /// the pre-join screen would otherwise get nothing from the call.
    func retap(_ processes: [AudioObjectID]) throws {
        guard self.processes != nil, let description, tapID != kAudioObjectUnknown else { return }
        description.processes = processes
        var addr = address(kAudioTapPropertyDescription)
        var ref = Unmanaged.passUnretained(description).toOpaque()
        try check(AudioObjectSetPropertyData(tapID, &addr, 0, nil, UInt32(MemoryLayout<UnsafeMutableRawPointer>.size), &ref),
                  "set the tap's processes")
        self.processes = processes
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
