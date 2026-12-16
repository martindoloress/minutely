import CryptoKit
import Foundation
import Network
import Testing
@testable import notes

/// Downloading a folder model from a local server: all of it or none of it.
@Suite(.serialized) struct DownloadTests {
    static let good = ["a.bin": Data("first file".utf8), "sub/b.bin": Data("second file".utf8)]

    /// Serves `files` over HTTP on localhost; anything else is a 404.
    static func serve(_ files: [String: Data]) throws -> (NWListener, UInt16) {
        let listener = try NWListener(using: .tcp, on: .any)
        let ready = DispatchSemaphore(value: 0)
        listener.stateUpdateHandler = { if case .ready = $0 { ready.signal() } }
        listener.newConnectionHandler = { c in
            c.start(queue: .global())
            c.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { data, _, _, _ in
                let path = String(decoding: data ?? Data(), as: UTF8.self).split(separator: " ").dropFirst().first.map { String($0.dropFirst()) } ?? ""
                let body = files[path]
                let head = "HTTP/1.1 \(body == nil ? "404 Not Found" : "200 OK")\r\nContent-Length: \(body?.count ?? 0)\r\nConnection: close\r\n\r\n"
                c.send(content: Data(head.utf8) + (body ?? Data()), completion: .contentProcessed { _ in c.cancel() })
            }
        }
        listener.start(queue: .global())
        ready.wait()
        return (listener, listener.port!.rawValue)
    }

    /// Downloads the pinned `good` files from a server that has `served`. Returns the
    /// model's folder and the error, if any.
    func download(_ served: [String: Data], over existing: Bool = false) throws -> (folder: URL, error: String?) {
        let (server, port) = try Self.serve(served)
        defer { server.cancel() }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).appendingPathComponent("model")
        if existing {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Data("old".utf8).write(to: folder.appendingPathComponent("a.bin"))
        }
        setenv("MINUTELY_TEST_MODEL", folder.path, 1)
        defer { unsetenv("MINUTELY_TEST_MODEL") }
        let model = Models.Model(
            id: "t", name: "Test model", env: "MINUTELY_TEST_MODEL", location: "t",
            files: Self.good.sorted { $0.key < $1.key }.map { path, data in
                Models.File(path: path, url: URL(string: "http://127.0.0.1:\(port)/\(path)")!, bytes: Int64(data.count),
                            sha256: SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined())
            }, revision: "abc")
        do {
            try Models.Download(model: model, out: .init(events: false)).run()
            return (folder, nil)
        } catch {
            return (folder, error.localizedDescription)
        }
    }

    func exists(_ url: URL) -> Bool { FileManager.default.fileExists(atPath: url.path) }

    @Test func fillsTheFolderAndMarksTheRevision() throws {
        let (folder, error) = try download(Self.good, over: true)
        defer { try? FileManager.default.removeItem(at: folder.deletingLastPathComponent()) }
        #expect(error == nil)
        for (path, data) in Self.good { #expect(try Data(contentsOf: folder.appendingPathComponent(path)) == data) }
        #expect(try String(contentsOf: folder.appendingPathComponent(Models.revisionFile), encoding: .utf8) == "abc")
        #expect(!exists(folder.appendingPathExtension("part")))
    }

    @Test func refusesAChangedFile() throws {
        var served = Self.good
        served["sub/b.bin"] = Data("Second file".utf8) // same size
        let (folder, error) = try download(served)
        #expect(error?.contains("SHA-256") == true)
        #expect(!exists(folder) && !exists(folder.appendingPathExtension("part")))
    }

    @Test func refusesAMissingOrShortFile() throws {
        var served = Self.good
        served["sub/b.bin"] = nil
        var (folder, error) = try download(served)
        #expect(error?.contains("404") == true)
        #expect(!exists(folder))
        served["sub/b.bin"] = Data("sec".utf8)
        (folder, error) = try download(served)
        #expect(error?.contains("stopped early") == true)
        #expect(!exists(folder))
    }
}
