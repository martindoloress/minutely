import AVFoundation
import Foundation

/// Records the default input device with AVAudioEngine.
final class MicCapture {
    private let engine = AVAudioEngine()

    static func ensurePermission() throws {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized:
            return
        case .notDetermined:
            let done = DispatchSemaphore(value: 0)
            var granted = false
            AVCaptureDevice.requestAccess(for: .audio) { granted = $0; done.signal() }
            done.wait()
            if granted { return }
        default:
            break
        }
        throw NSError(domain: "notes", code: 1, userInfo: [NSLocalizedDescriptionKey:
            "microphone access denied. Allow Minutely (or your terminal app, for the CLI) under System Settings → Privacy & Security → Microphone, then try again."])
    }

    func start(writer: TrackWriter) throws {
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        log("me: mic format \(format)")
        input.installTap(onBus: 0, bufferSize: 4096, format: format) { buffer, time in
            writer.write(buffer, hostTime: time.hostTime)
        }
        engine.prepare()
        try engine.start()
    }

    func stop() {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}
