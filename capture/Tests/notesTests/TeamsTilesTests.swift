import Foundation
import Testing
@testable import notes

/// Reading Teams' tiles (milestone 6, step 3). Every name here is made up.
@Suite struct TeamsTilesTests {
    static let quiet = ["___dv8x4j0", "fui-Flex"], lit = ["___1vvhwjq", "fui-Flex", "vdi-frame-occlusion"]
    /// The parts every tile has, and the one a camera that's off puts before them.
    static let always = [["___19sw0rl", "fui-Primitive"], ["___jl63on0", "fui-Primitive"]]
    static let cameraOff = ["___1eev0rn", "fui-Primitive"]

    func tile(_ label: String, texts: [String] = [], _ light: [String] = quiet) -> TeamsTiles.Tile? {
        TeamsTiles.parse(label: label, texts: texts, parts: Self.always + [light])
    }

    /// The tiles of the test call on 2026-12-16.
    @Test func theLightIsFoundWhereverItIs() {
        func read(_ parts: [[String]]) -> TeamsTiles.Tile? {
            TeamsTiles.parse(label: "Sam Ito, Context menu is available", texts: [], parts: parts)
        }
        let off = [Self.cameraOff] + Self.always
        #expect(read(off + [Self.lit])?.lit == true)
        #expect(read(off + [Self.quiet])?.lit == false && read(off + [Self.quiet])?.highlight == true)
        // Muted, with the camera off: three parts, none of which light up.
        #expect(read(off)?.highlight == false)
        #expect(read(Self.always)?.highlight == false)
    }

    @Test func labels() throws {
        let guest = try #require(tile("Priya Shah Unverified, video is on, muted, Context menu is available"))
        #expect(guest.name == "Priya Shah" && guest.muted && !guest.lit && guest.highlight)
        let role = try #require(tile("Sam Ito, Has control of production tools, Context menu is available", Self.lit))
        #expect(role.name == "Sam Ito" && !role.muted && role.lit)
        #expect(tile("Sam Ito, unmuted, Context menu is available")?.muted == false)
        let outside = try #require(tile("Ana Ruiz External unfamiliar, muted, Context menu is available"))
        #expect(outside.name == "Ana Ruiz" && outside.muted)
        #expect(tile("Ruiz, Ana External unfamiliar, muted, Context menu is available", texts: ["Ruiz, Ana"])?.name == "Ruiz, Ana")
        // A name that happens to have the word in it.
        #expect(tile("Muted Mule, Context menu is available")?.muted == false)
    }

    @Test func aNameWithACommaComesFromTheTilesText() {
        let label = "Shah, Priya, muted, Context menu is available"
        #expect(tile(label, texts: ["PS", "Shah, Priya"])?.name == "Shah, Priya")
        #expect(tile(label, texts: ["Shah, Priya"])?.muted == true)
        #expect(tile("Shah, Priya Unverified, Context menu is available", texts: ["Shah, Priya"])?.name == "Shah, Priya")
        // Text that's only the start of the name doesn't cut it short.
        #expect(tile("Priya Shah, Context menu is available", texts: ["Priya"])?.name == "Priya Shah")
    }

    @Test func yourOwnTileAndOtherMenusArentTiles() {
        #expect(!TeamsTiles.isTile("Myself video, Alex Roe, muted, Has context menu"))
        #expect(!TeamsTiles.isTile("Content shared by Sam Ito"))
        #expect(TeamsTiles.isTile("Sam Ito, Context menu is available"))
    }

    func person(_ name: String, lit: Bool = false, muted: Bool = false, highlight: Bool = true) -> TeamsTiles.Tile {
        .init(name: name, muted: muted, lit: lit, highlight: highlight, classes: [])
    }

    @Test func onlyChangesAreWritten() {
        var t = TeamsTiles.Timeline()
        let first = t.update(at: 1, tiles: [person("Sam"), person("Priya")])
        #expect(first.map(\.readable) == [true, nil, nil])
        #expect(first.compactMap(\.tile) == ["Priya", "Sam"])
        #expect(t.update(at: 2, tiles: [person("Sam"), person("Priya")]).isEmpty)
        let on = t.update(at: 3.001, tiles: [person("Sam", lit: true), person("Priya")])
        #expect(on.count == 1 && on[0].tile == "Sam" && on[0].speaking == true && on[0].t == 3)
        #expect(t.update(at: 4, tiles: [person("Sam", lit: true)]) == [.init(t: 4, gone: "Priya")])
        #expect(t.readableSeconds == 3)
    }

    @Test func litWhileMutedIsntSpeech() {
        var t = TeamsTiles.Timeline()
        #expect(t.update(at: 1, tiles: [person("Sam", lit: true, muted: true)]).last?.speaking == false)
    }

    @Test func unreadableStretches() {
        var t = TeamsTiles.Timeline()
        #expect(t.update(at: 0, tiles: [], blocked: "no-teams") == [.init(t: 0, readable: false, why: "no-teams")])
        #expect(t.update(at: 1, tiles: []) == [.init(t: 1, readable: false, why: "no-tiles")])
        _ = t.update(at: 2, tiles: [person("Sam", lit: true)])
        // You share: the tiles stay, without the part that lights up.
        let sharing = t.update(at: 5, tiles: [person("Sam", highlight: false)])
        #expect(sharing.first == .init(t: 5, readable: false, why: "no-highlight"))
        #expect(sharing.last?.speaking == false && sharing.last?.highlight == false)
        // Minimised, then back: the person is written again in full.
        #expect(t.update(at: 8, tiles: [], blocked: "minimised").map(\.why) == ["minimised", nil])
        #expect(t.update(at: 9, tiles: [person("Sam", lit: true)]).map(\.speaking) == [nil, true])
        #expect(t.readableSeconds == 3)
    }

    @Test func everyoneMutedIsSilenceNotABlindSpot() {
        var t = TeamsTiles.Timeline()
        #expect(t.update(at: 1, tiles: [person("Sam", muted: true, highlight: false)]).first?.readable == true)
        // Someone unmuted whose highlight can't be seen might be talking.
        let lines = t.update(at: 2, tiles: [person("Sam", muted: true, highlight: false), person("Priya", highlight: false)])
        #expect(lines.first?.why == "no-highlight")
    }

    @Test func twoTilesWithOneName() {
        var t = TeamsTiles.Timeline()
        let line = t.update(at: 1, tiles: [person("Sam", muted: true), person("Sam", lit: true)]).last
        #expect(line?.count == 2 && line?.speaking == true && line?.muted == false)
    }

    @Test func linesRoundTrip() throws {
        let lines: [TeamsTiles.Line] = [.init(t: 0, version: 1), .init(t: 1.25, tile: "Sam", speaking: true, muted: false)]
        let text = String(decoding: TeamsTiles.encode(lines), as: UTF8.self)
        let back = try text.split(separator: "\n").map { try JSONDecoder().decode(TeamsTiles.Line.self, from: Data($0.utf8)) }
        #expect(back == lines)
        #expect(text.hasPrefix("{\"t\":0,\"version\":1}\n"))
    }

    /// Whatever Teams is doing (or if it isn't there), stopping never waits long for it.
    @Test func stoppingIsQuick() {
        let start = Date()
        let watcher = TeamsTiles.Watcher(seconds: { Date().timeIntervalSince(start) }) { _ in }
        watcher.start()
        Thread.sleep(forTimeInterval: 0.3)
        let stop = Date()
        watcher.stop()
        #expect(Date().timeIntervalSince(stop) < 1.5)
    }
}
