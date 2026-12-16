import CryptoKit
import Foundation

/// The models Minutely uses, pinned: each comes from a fixed Hugging Face commit and
/// every file must match its size and SHA-256, so a changed or broken file is never
/// put in place. `notes check` and `notes models` both use these.
enum Models {
    struct File {
        /// Where it goes inside a folder model; empty for a model that's one file.
        let path: String
        let url: URL
        let bytes: Int64
        let sha256: String
    }

    struct Model {
        let id: String
        let name: String
        /// The env var that points to another copy, if there is one.
        var env: String? = nil
        /// Its file or folder in the models folder.
        let location: String
        let files: [File]
        /// For a folder model: the commit, written to `.fluidaudio-revision` in the
        /// folder, which FluidAudio needs to load it offline.
        var revision: String? = nil
        /// Everything works without it, so it's never a failing check.
        var optional = false

        var bytes: Int64 { files.reduce(0) { $0 + $1.bytes } }
        var isFolder: Bool { revision != nil }

        private var override: String? { env.flatMap { ProcessInfo.processInfo.environment[$0] } }

        /// Where it's read from: the env override, else the models folder.
        var file: URL {
            if let override { return URL(fileURLWithPath: override) }
            return Models.folder.appendingPathComponent(location)
        }

        var overridden: Bool { override != nil }

        /// Size on disk (of the pinned files, for a folder), or nil if it isn't there.
        var sizeOnDisk: Int64? {
            guard FileManager.default.fileExists(atPath: file.path) else { return nil }
            return files.reduce(0) { $0 + (Models.size($1, in: file) ?? 0) }
        }

        /// In place and the pinned size. A file set by the env var only has to look
        /// like a model (100 KB or more), since it can be a different one on purpose.
        var present: Bool {
            if overridden { return (sizeOnDisk ?? 0) >= 100_000 }
            if let revision {
                let marker = try? String(contentsOf: file.appendingPathComponent(Models.revisionFile), encoding: .utf8)
                guard marker == revision else { return false }
            }
            return files.allSatisfy { Models.size($0, in: file) == $0.bytes }
        }
    }

    static let revisionFile = ".fluidaudio-revision"
    static var folder: URL { Paths.root.appendingPathComponent("models", isDirectory: true) }

    static func place(_ f: File, in root: URL) -> URL { f.path.isEmpty ? root : root.appendingPathComponent(f.path) }

    private static func size(_ f: File, in root: URL) -> Int64? {
        ((try? FileManager.default.attributesOfItem(atPath: place(f, in: root).path))?[.size] as? NSNumber)?.int64Value
    }

    static let whisper = Model(
        id: "whisper-model", name: "Whisper model", env: "MINUTELY_MODEL", location: "ggml-large-v3-turbo.bin",
        files: [File(
            path: "",
            url: URL(string: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo.bin")!,
            bytes: 1_624_555_275,
            sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69")])

    /// Silero voice activity detection. Without it Whisper invents stock phrases over silence.
    static let vad = Model(
        id: "vad-model", name: "Voice detection model", env: "MINUTELY_VAD_MODEL", location: "ggml-silero-v5.1.2.bin",
        files: [File(
            path: "",
            url: URL(string: "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v5.1.2.bin")!,
            bytes: 885_098,
            sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf")])

    /// Tells the voices on the Others track apart (milestone 6): pyannote Community-1,
    /// WeSpeaker and the BUT Speech@FIT PLDA as Core ML, converted by Fluid Inference
    /// (CC-BY-4.0). The commit is the one FluidAudio 0.18.7 pins; move them together.
    /// The folder is the one FluidAudio looks for in the models folder.
    static let voices: Model = {
        let commit = "df2625ac79a7ac6b65ad868fee6d80f320da4232"
        let pins: [(String, Int64, String)] = [
            ("Embedding.mlmodelc/analytics/coremldata.bin", 243, "8d6706436639b53830b4dbe8aaf9c9a843f7f582d63e16f3cb8bb7c6ccd58682"),
            ("Embedding.mlmodelc/coremldata.bin", 704, "4a705bac27d151d9642f37609296042a15602a42253039e0921dc9e75da7e004"),
            ("Embedding.mlmodelc/metadata.json", 2_818, "1854371eb6b438fb8aeac96afb45c999af7902581c06afdfcd7ff3cb1ce66be5"),
            ("Embedding.mlmodelc/model.mil", 78_432, "22fa958aef72a561c21f874a07cbdcd30fdf40ee961c0bc2fb67c119273b46d3"),
            ("Embedding.mlmodelc/weights/weight.bin", 13_412_288, "99356b2985b8d43880a657024d941d450b38820451ccff903f76ed4e52d1868b"),
            ("FBank.mlmodelc/analytics/coremldata.bin", 243, "0e8bd3a8b82ac123580989f490e4d9245127c535857630b543311268accc3f0a"),
            ("FBank.mlmodelc/coremldata.bin", 853, "57ac436bb0671cbb5527a339134d695f752eb77f7a18966b93c6835335595759"),
            ("FBank.mlmodelc/metadata.json", 3_409, "2623785f5d186893b82d01e84aa33a7704ef763c3309e02055f22dc9d871ce9a"),
            ("FBank.mlmodelc/model.mil", 15_667, "27aaeb21569e81bdbe2eef87789f50a37cfea800039bd134448a9417de2f30ed"),
            ("FBank.mlmodelc/weights/weight.bin", 1_776_896, "9e83fdd3ea78064b078069e4d9141603c61c47a27fd19e7e3142ff7476f8db36"),
            ("PldaRho.mlmodelc/analytics/coremldata.bin", 243, "8940ea6044dbcbefa22da8cc41e0b485e1fb5ed89aecaf37c6e0c483a97ddcd7"),
            ("PldaRho.mlmodelc/coremldata.bin", 763, "4d9741477f721c79b09fcdfe455110c4b7d4272e2de3496bf1729d966d3ee418"),
            ("PldaRho.mlmodelc/metadata.json", 2_749, "b314cf25a93e46b4076883a6f5a2f8848b73c3851bd9d36074d067f35a1c7945"),
            ("PldaRho.mlmodelc/model.mil", 7_613, "83aee2e5310d19b5f202aea97d07a0e12102556d1b32ef3ed08b36f7f9725041"),
            ("PldaRho.mlmodelc/weights/weight.bin", 200_192, "80f7d229202636d372428c90596f11a91545f07da77259f07153aaf225914a36"),
            ("Segmentation.mlmodelc/analytics/coremldata.bin", 243, "64265f8e7ad41a5f68d630c15288c2499cca5892ad49e20096819cdeac004cdb"),
            ("Segmentation.mlmodelc/coremldata.bin", 812, "ea51481b8bd3e496ad3cf16f066ddaa37f20e8772eaac76b3393c28de20e06bc"),
            ("Segmentation.mlmodelc/metadata.json", 3_410, "88dbf0b07208fe142e1729c2b4c974ad3599fcb2ae5d5f18fce782b225384124"),
            ("Segmentation.mlmodelc/model.mil", 43_063, "d37e4ce30b406a6b34f765f769b9baed3178cc0c2b2e299c641daa43a052dd3f"),
            ("Segmentation.mlmodelc/weights/weight.bin", 5_959_360, "c3189a64946c75bc24fcb98afe89ad78c52bdbadfdf65e857fb1b81e2cc9fbb2"),
            ("plda-parameters.json", 89_416, "38ee28d4269c076cef254ee760bbd811f0738a92e0f01f9699ad372828c5de8f")
        ]
        return Model(
            id: "voices-model", name: "Speaker separation model", location: "speaker-diarization",
            files: pins.map { path, bytes, sha256 in
                File(path: path,
                     url: URL(string: "https://huggingface.co/FluidInference/speaker-diarization-coreml/resolve/\(commit)/\(path)")!,
                     bytes: bytes, sha256: sha256)
            },
            revision: commit, optional: true)
    }()

    /// The small one first, so a failure shows up straight away. The optional one
    /// last, so it can't hold up the two that transcription needs.
    static let all = [vad, whisper, voices]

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
                let state = m.present ? "✓" : m.optional ? "–" : "✗"
                let size = m.sizeOnDisk.map { m.present ? "" : " (\($0) bytes, expected \(m.bytes))" } ?? " (missing)"
                print("\(state) \(m.name)\(m.optional ? " (optional)" : ""): \(Check.tilde(m.file.path))\(size)")
            }
            if all.contains(where: { !$0.present }) { print("Download: notes models --download") }
            exit(all.contains { !$0.present && !$0.optional } ? 1 : 0)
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
            out.error(m, "\(m.env ?? "") points to \(m.file.path), which isn't a model. Fix or unset it; Minutely only downloads into its own models folder.")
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
        if !events && missing.isEmpty { print("The models are already downloaded.") }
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

    /// One model: each file streamed to `<name>.part` (a folder, for a folder model)
    /// and hashed as it comes, then checked. Once every file is right, the whole
    /// thing is renamed into place. Anything that fails is deleted.
    final class Download: NSObject, URLSessionDataDelegate {
        let model: Model
        let out: Output
        let part: URL
        private var handle: FileHandle?
        private var hasher = SHA256()
        /// Bytes of the current file, and of the files before it.
        private var received: Int64 = 0
        private var before: Int64 = 0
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
            part = model.file.appendingPathExtension("part")
            super.init()
            try FileManager.default.createDirectory(at: part.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? FileManager.default.removeItem(at: part) // starts again from nothing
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
            defer { session.finishTasksAndInvalidate() }

            do {
                for file in model.files { try fetch(file, session) }
                if let revision = model.revision {
                    try Data(revision.utf8).write(to: part.appendingPathComponent(Models.revisionFile))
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

        private func fetch(_ file: File, _ session: URLSession) throws {
            let target = Models.place(file, in: part)
            try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            FileManager.default.createFile(atPath: target.path, contents: nil)
            let handle = try FileHandle(forWritingTo: target)
            defer { try? handle.close() }
            self.handle = handle
            hasher = SHA256()
            received = 0
            status = 0
            session.dataTask(with: file.url).resume()
            finished.wait()

            if let failure { throw failure }
            guard status == 200 else {
                throw Models.error("Hugging Face answered HTTP \(status) for the \(model.name.lowercased()). Try again later.")
            }
            guard received == file.bytes else {
                throw Models.error("The download stopped early (\(megabytes(before + received)) of \(megabytes(model.bytes))). Try again.")
            }
            let hash = hasher.finalize().map { String(format: "%02x", $0) }.joined()
            guard hash == file.sha256 else {
                throw Models.error("The downloaded \(model.name.lowercased()) isn't the expected file (its SHA-256 doesn't match), so it was deleted. Try again; if it keeps happening, something on the network is changing it.")
            }
            before += received
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
            status = (response as? HTTPURLResponse)?.statusCode ?? 0
            completionHandler(status == 200 ? .allow : .cancel)
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
            do {
                try handle?.write(contentsOf: data)
            } catch {
                failure = Models.error("Can't write \(part.path): \(error.localizedDescription)")
                dataTask.cancel()
                return
            }
            hasher.update(data: data)
            received += Int64(data.count)
            if Date().timeIntervalSince(lastReport) >= 0.25 {
                lastReport = Date()
                out.progress(model, before + received)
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
            if status == 200 { out.progress(model, before + received) }
            finished.signal()
        }
    }

    static func error(_ message: String) -> NSError {
        NSError(domain: "notes", code: 5, userInfo: [NSLocalizedDescriptionKey: message])
    }
}
