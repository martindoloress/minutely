import AVFoundation
import Foundation

/// Records the default input device with AVAudioEngine.
final class MicCapture {
    private var engine = AVAudioEngine()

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

    private var writer: TrackWriter?
    private var observer: NSObjectProtocol?

    /// Starts recording into `writer`. Call `start`, `restart` and `stop` on the main queue.
    func start(writer: TrackWriter) throws {
        self.writer = writer
        try begin()
    }

    /// Starts the engine again with the input's current format. The writer fills
    /// the time it was away with silence, so the tracks stay lined up.
    func restart(reason: String) {
        guard writer != nil else { return } // stopped
        log("me: \(reason), restarting the mic")
        end()
        // A fresh engine: an old one can keep using the input device it started with.
        engine = AVAudioEngine()
        do { try begin() } catch { log("me: couldn't restart the mic: \(error.localizedDescription)") }
    }

    private func begin() throws {
        guard let writer else { return }
        // The engine stops itself when the input device's setup changes: Teams turning
        // on voice processing as it joins a call, a headset connecting, the default
        // input changing. Without a restart the rest of the meeting has no mic.
        observer = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
        ) { [weak self] _ in
            self?.restart(reason: "the audio setup changed")
        }
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        log("me: mic format \(format)")
        // No input device: installing a tap with this format would crash.
        guard format.sampleRate > 0, format.channelCount > 0 else {
            throw NSError(domain: "notes", code: 3, userInfo: [NSLocalizedDescriptionKey:
                "no microphone found. Connect one or choose an input in System Settings → Sound."])
        }
        input.installTap(onBus: 0, bufferSize: 4096, format: format) { buffer, time in
            writer.write(buffer, hostTime: time.hostTime)
        }
        engine.prepare()
        try engine.start()
    }

    func stop() {
        writer = nil
        end()
    }

    private func end() {
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}
