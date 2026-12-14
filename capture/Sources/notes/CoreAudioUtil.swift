import AudioToolbox
import CoreAudio
import Foundation

struct CoreAudioError: Error, CustomStringConvertible {
    let what: String
    let status: OSStatus
    var description: String {
        // Many Core Audio errors are four-char codes ('who?', '!obj', ...).
        let be = UInt32(bitPattern: status).bigEndian
        let bytes = withUnsafeBytes(of: be) { Array($0) }
        let fourCC = bytes.allSatisfy({ $0 >= 0x20 && $0 < 0x7F })
            ? " '\(String(decoding: bytes, as: UTF8.self))'" : ""
        return "\(what) failed: \(status)\(fourCC)"
    }
}

@discardableResult
func check(_ status: OSStatus, _ what: @autoclosure () -> String) throws -> OSStatus {
    guard status == noErr else { throw CoreAudioError(what: what(), status: status) }
    return status
}

func address(_ selector: AudioObjectPropertySelector,
             scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal,
             element: AudioObjectPropertyElement = kAudioObjectPropertyElementMain) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress(mSelector: selector, mScope: scope, mElement: element)
}

extension AudioObjectID {
    static let system = AudioObjectID(kAudioObjectSystemObject)

    func read<T: BitwiseCopyable>(_ selector: AudioObjectPropertySelector, default value: T,
                 scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) throws -> T {
        var addr = address(selector, scope: scope)
        var size = UInt32(MemoryLayout<T>.size)
        var out = value
        try check(AudioObjectGetPropertyData(self, &addr, 0, nil, &size, &out), "read \(selector) on \(self)")
        return out
    }

    func readArray<T: BitwiseCopyable>(_ selector: AudioObjectPropertySelector, of _: T.Type, zero: T) throws -> [T] {
        var addr = address(selector)
        var size: UInt32 = 0
        try check(AudioObjectGetPropertyDataSize(self, &addr, 0, nil, &size), "size of \(selector)")
        var items = [T](repeating: zero, count: Int(size) / MemoryLayout<T>.size)
        try check(AudioObjectGetPropertyData(self, &addr, 0, nil, &size, &items), "read \(selector)")
        return items
    }

    func readString(_ selector: AudioObjectPropertySelector) throws -> String {
        var addr = address(selector)
        var size = UInt32(MemoryLayout<CFString?>.size)
        var out: Unmanaged<CFString>?
        try check(AudioObjectGetPropertyData(self, &addr, 0, nil, &size, &out), "read string \(selector)")
        return out?.takeRetainedValue() as String? ?? ""
    }

    static func defaultOutputDevice() throws -> AudioObjectID {
        try AudioObjectID.system.read(kAudioHardwarePropertyDefaultOutputDevice, default: AudioObjectID(0))
    }
}

/// One entry from kAudioHardwarePropertyProcessObjectList.
struct AudioProcess {
    let objectID: AudioObjectID
    let pid: pid_t
    let bundleID: String
    let isRunningOutput: Bool
    let isRunningInput: Bool

    var name: String {
        var buf = [CChar](repeating: 0, count: Int(MAXPATHLEN))
        return proc_name(pid, &buf, UInt32(buf.count)) > 0 ? String(cString: buf) : "?"
    }

    static func all() throws -> [AudioProcess] {
        let ids = try AudioObjectID.system.readArray(kAudioHardwarePropertyProcessObjectList,
                                                     of: AudioObjectID.self, zero: 0)
        return ids.compactMap { id in
            guard let pid: pid_t = try? id.read(kAudioProcessPropertyPID, default: -1) else { return nil }
            let out: UInt32 = (try? id.read(kAudioProcessPropertyIsRunningOutput, default: 0)) ?? 0
            let inp: UInt32 = (try? id.read(kAudioProcessPropertyIsRunningInput, default: 0)) ?? 0
            let bundle = (try? id.readString(kAudioProcessPropertyBundleID)) ?? ""
            return AudioProcess(objectID: id, pid: pid, bundleID: bundle,
                                isRunningOutput: out != 0, isRunningInput: inp != 0)
        }
    }

    /// Every audio process that belongs to Teams. New Teams is `com.microsoft.teams2`
    /// and can play call audio from a helper process (e.g. `...teams2.helper`), so we
    /// match on the bundle prefix and on the executable name.
    static func teams() throws -> [AudioProcess] {
        try all().filter { p in
            p.bundleID.hasPrefix("com.microsoft.teams") || p.name.localizedCaseInsensitiveContains("teams")
        }
    }
}
