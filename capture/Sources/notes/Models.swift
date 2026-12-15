import CryptoKit
import Foundation

/// The two models Minutely needs, pinned: each comes from a fixed Hugging Face
/// commit and must match its size and SHA-256, so a changed or broken file is
/// never put in place. `notes check` and `notes models` both use these.
enum Models {
    struct Model {
        let id: String
        let name: String
        let env: String
        let url: URL
        let bytes: Int64
        let sha256: String

        /// Where it's read from: the env override, else the models folder.
        var file: URL {
            if let p = ProcessInfo.processInfo.environment[env] { return URL(fileURLWithPath: p) }
            return Paths.root.appendingPathComponent("models/\(url.lastPathComponent)")
        }

        var overridden: Bool { ProcessInfo.processInfo.environment[env] != nil }

        /// Size on disk, or nil if it isn't there.
        var sizeOnDisk: Int64? {
            ((try? FileManager.default.attributesOfItem(atPath: file.path))?[.size] as? NSNumber)?.int64Value
        }

        /// In place and the pinned size. A file set by the env var only has to look
        /// like a model (100 KB or more), since it can be a different one on purpose.
        var present: Bool {
            guard let size = sizeOnDisk else { return false }
            return overridden ? size >= 100_000 : size == bytes
        }
    }

    static let whisper = Model(
        id: "whisper-model", name: "Whisper model", env: "MINUTELY_MODEL",
        url: URL(string: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo.bin")!,
        bytes: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69")

    /// Silero voice activity detection. Without it Whisper invents stock phrases over silence.
    static let vad = Model(
        id: "vad-model", name: "Voice detection model", env: "MINUTELY_VAD_MODEL",
        url: URL(string: "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v5.1.2.bin")!,
        bytes: 885_098,
        sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf")

    /// Small one first, so a failure shows up straight away.
    static let all = [vad, whisper]

    static func megabytes(_ bytes: Int64) -> String {
        bytes < 10_000_000 ? String(format: "%.1f MB", Double(bytes) / 1e6) : "\(bytes / 1_000_000) MB"
    }

    // MARK: notes models

    /// `notes models`: what's there. With `download`, fetches what's missing.
    /// With `events`, prints JSON lines (start, progress, done, error, cancelled)
    /// and cancels when stdin closes (the app's Cancel, or the app quitting).
    static func run(download: Bool, events: Bool) -> Never {
        if !download {
            for m in all {
                let state = m.present ? "✓" : "✗"
                let size = m.sizeOnDisk.map { m.present ? "" : " (\($0) bytes, expected \(m.bytes))" } ?? " (missing)"
                print("\(state) \(m.name): \(Check.tilde(m.file.path))\(size)")
            }
            if all.contains(where: { !$0.present }) {
                print("Download: notes models --download")
                exit(1)
            }
            exit(0)
        }

        let missing = all.filter { !$0.present }
        let out = Output(events: events)
        if events {
            Thread.detachNewThread {
                _ = FileHandle.standardInput.readDataToEndOfFile()
                Download.cancel(out)
            }
        }
        for sig in [SIGINT, SIGTERM] {
            signal(sig, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: sig, queue: .global())
            source.setEventHandler { Download.cancel(out) }
            source.resume()
            signalSources.append(source)
        }

        if let m = missing.first(where: \.overridden) {
            out.error(m, "\(m.env) points to \(m.file.path), which isn't a model. Fix or unset it; Minutely only downloads into its own models folder.")
            exit(1)
        }
        let needed = missing.reduce(Int64(0)) { $0 + $1.bytes }
        if needed > 0, let free = freeSpace(Paths.root), free < needed + 500_000_000 {
            out.error(missing[0], "Not enough disk space: the models need \(megabytes(needed)) and there's \(megabytes(free)) free.")
            exit(1)
        }
        for m in missing {
            do {
                try Download(model: m, out: out).run()
            } catch {
                out.error(m, error.localizedDescription)
                exit(1)
            }
        }
        if !events && missing.isEmpty { print("Both models are already downloaded.") }
        exit(0)
    }

    nonisolated(unsafe) private static var signalSources: [DispatchSourceSignal] = []

    private static func freeSpace(_ dir: URL) -> Int64? {
        var url = dir
        while !FileManager.default.fileExists(atPath: url.path), url.pathComponents.count > 1 { url.deleteLastPathComponent() }
        return (try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage
    }

    /// Events on stdout, or a progress line on stderr for a person.
    struct Output {
        let events: Bool

        func start(_ m: Model) {
            if events { emit(["event": "start", "id": m.id, "name": m.name, "total": m.bytes]) }
        }

        func progress(_ m: Model, _ bytes: Int64) {
            if events {
                emit(["event": "progress", "id": m.id, "name": m.name, "bytes": bytes, "total": m.bytes])
            } else {
                eprint("\rDownloading the \(m.name.hasPrefix("Whisper") ? m.name : m.name.lowercased()): \(megabytes(bytes)) of \(megabytes(m.bytes))   ")
            }
        }

        func done(_ m: Model) {
            if events { emit(["event": "done", "id": m.id, "name": m.name, "path": m.file.path]) }
            else { eprint("\rDownloaded the \(m.name.lowercased()) to \(Check.tilde(m.file.path))          \n") }
        }

        func error(_ m: Model, _ message: String) {
            if events { emit(["event": "error", "id": m.id, "name": m.name, "message": message]) }
            else { eprint("\nnotes: \(message)\n") }
        }

        func cancelled() {
            if events { emit(["event": "cancelled"]) } else { eprint("\nCancelled.\n") }
        }
    }

    /// One file: streamed to `<name>.part` and hashed as it comes, then checked
    /// and renamed into place. Anything that fails is deleted.
    final class Download: NSObject, URLSessionDataDelegate {
        let model: Model
        let out: Output
        let part: URL
        private let handle: FileHandle
        private var hasher = SHA256()
        private var received: Int64 = 0
        private var status = 0
        private var failure: Error?
        private var lastReport = Date.distantPast
        private let finished = DispatchSemaphore(value: 0)

        /// The .part being written, so a cancel can delete it.
        nonisolated(unsafe) private static var current: URL?
        private static let lock = NSLock()

        init(model: Model, out: Output) throws {
            self.model = model
            self.out = out
            let part = model.file.appendingPathExtension("part")
            self.part = part
            try FileManager.default.createDirectory(at: part.deletingLastPathComponent(), withIntermediateDirectories: true)
            FileManager.default.createFile(atPath: part.path, contents: nil) // starts again from nothing
            handle = try FileHandle(forWritingTo: part)
            super.init()
            Download.lock.withLock { Download.current = part }
        }

        static func cancel(_ out: Output) -> Never {
            lock.lock() // held until exit, so no download can finish in the meantime
            if let current { try? FileManager.default.removeItem(at: current) }
            out.cancelled()
            exit(130)
        }

        func run() throws {
            out.start(model)
            out.progress(model, 0)
            let queue = OperationQueue()
            queue.maxConcurrentOperationCount = 1
            let config = URLSessionConfiguration.ephemeral
            config.timeoutIntervalForRequest = 60 // no data for a minute: give up
            let session = URLSession(configuration: config, delegate: self, delegateQueue: queue)
            session.dataTask(with: model.url).resume()
            finished.wait()
            session.finishTasksAndInvalidate()
            try? handle.close()

            do {
                if let failure { throw failure }
                guard status == 200 else {
                    throw Models.error("Hugging Face answered HTTP \(status) for the \(model.name.lowercased()). Try again later.")
                }
                guard received == model.bytes else {
                    throw Models.error("The download stopped early (\(megabytes(received)) of \(megabytes(model.bytes))). Try again.")
                }
                let hash = hasher.finalize().map { String(format: "%02x", $0) }.joined()
                guard hash == model.sha256 else {
                    throw Models.error("The downloaded \(model.name.lowercased()) isn't the expected file (its SHA-256 doesn't match), so it was deleted. Try again; if it keeps happening, something on the network is changing it.")
                }
                try Download.lock.withLock {
                    try? FileManager.default.removeItem(at: model.file) // a broken earlier copy
                    try FileManager.default.moveItem(at: part, to: model.file)
                    Download.current = nil
                }
                out.done(model)
            } catch {
                Download.lock.withLock {
                    try? FileManager.default.removeItem(at: part)
                    Download.current = nil
                }
                throw error
            }
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
            status = (response as? HTTPURLResponse)?.statusCode ?? 0
            completionHandler(status == 200 ? .allow : .cancel)
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
            do {
                try handle.write(contentsOf: data)
            } catch {
                failure = Models.error("Can't write \(part.path): \(error.localizedDescription)")
                dataTask.cancel()
                return
            }
            hasher.update(data: data)
            received += Int64(data.count)
            if Date().timeIntervalSince(lastReport) >= 0.25 {
                lastReport = Date()
                out.progress(model, received)
            }
        }

        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
            if failure == nil, let error {
                if status == 0 {
                    failure = Models.error("Can't reach huggingface.co: \(error.localizedDescription) Check the network or VPN, then try again.")
                } else if status == 200 {
                    failure = Models.error("The download failed: \(error.localizedDescription) Try again.")
                }
            }
            if status == 200 { out.progress(model, received) }
            finished.signal()
        }
    }

    static func error(_ message: String) -> NSError {
        NSError(domain: "notes", code: 5, userInfo: [NSLocalizedDescriptionKey: message])
    }
}
