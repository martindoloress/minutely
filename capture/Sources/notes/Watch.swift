import ApplicationServices
import CoreAudio
import Foundation

/// `notes watch`: reports when Teams starts and stops using the microphone, which is
/// how the app knows you've joined a call. It only reads Core Audio's process list
/// (the same one `list-audio-procs` shows), so nothing is recorded and no microphone
/// permission is needed.
///
/// It also reports each Join screen Teams opens, if Accessibility is allowed: Teams
/// can keep the mic for a while after one is closed (17 seconds and more, seen
/// 2026-12-17), so the mic alone can miss the next meeting. And it reports when you're
/// in a call, by its Leave button, which tells leaving from the mic dropping for a moment.
///
/// With `--json` it prints a `{"event":"mic","teams":true|false,...}` line at start
/// and on every change, `{"event":"join-screen"}` for each Join screen,
/// `{"event":"call","on":true|false}` on joining and leaving, and exits when stdin closes (the app quit). The app decides
/// what a change means (the 30-second rule and so on); this only reports.
enum Watch {
    /// Polling once a second is cheap (a few property reads per Teams process) and,
    /// unlike property listeners, also sees Teams processes that appear later.
    static let interval: TimeInterval = 1

    static func now() -> (on: Bool, using: [String]) {
        let teams = (try? AudioProcess.teams()) ?? []
        let using = teams.filter(\.isRunningInput).map { "\($0.pid) \($0.bundleID.isEmpty ? $0.name : $0.bundleID)" }
        return (!using.isEmpty, using)
    }

    static func run(json: Bool) -> Never {
        if json {
            // Stop when stdin closes, so the watcher never outlives the app.
            Thread.detachNewThread {
                while readLine() != nil {}
                exit(0)
            }
        } else {
            eprint("Watching Teams' use of the microphone. Ctrl-C stops.\n")
        }
        var last: Bool?
        let calls = CallWindows()
        var inCall = false
        while true {
            let (on, using) = now()
            if on != last {
                let at = CalendarLookup.iso(Date())
                if json {
                    emit(["event": "mic", "teams": on, "at": at, "processes": using])
                } else {
                    let time = DateFormatter.localizedString(from: Date(), dateStyle: .none, timeStyle: .medium)
                    print("\(time)  Teams mic \(on ? "ON " : "off")  \(using.joined(separator: ", "))")
                    fflush(stdout)
                }
                last = on
            }
            // After the mic's line, so the app has the call before its Join screen.
            guard on || inCall else {
                Thread.sleep(forTimeInterval: interval)
                continue
            }
            if autoreleasepool(invoking: { calls.update() }) {
                if json {
                    emit(["event": "join-screen", "at": CalendarLookup.iso(Date())])
                } else {
                    print("Teams opened a Join screen")
                    fflush(stdout)
                }
            }
            if calls.inCall != inCall {
                inCall = calls.inCall
                if json {
                    emit(["event": "call", "on": inCall, "at": CalendarLookup.iso(Date())])
                } else {
                    print(inCall ? "In a call" : "Left the call")
                    fflush(stdout)
                }
            }
            Thread.sleep(forTimeInterval: interval)
        }
    }
}

/// Teams' Join screens and calls, found by their Join and Leave buttons. Each meeting gets
/// its own window, with a button in it within a second, so other windows are only searched
/// for their first 30 seconds.
final class CallWindows {
    static let joinButton = "prejoin-join-button"
    static let leaveButton = "hangup-button"
    private static let searchFor: TimeInterval = 30
    private typealias AX = TeamsTiles.Reader

    private struct Window {
        var element: AXUIElement
        var since = Date()
        /// It had a Join screen or a call in it, so it's searched for as long as it's open.
        var joined = false
        var called = false
    }

    private var app: AXUIElement?
    private var pid: pid_t = 0
    private var windows: [Window] = []
    private var leave: AXUIElement?
    /// The Leave button is there: you're in a call.
    private(set) var inCall = false

    /// Looks again. Says whether a Join screen has opened since the last time (each window counts once).
    func update() -> Bool {
        guard AXIsProcessTrusted() else { return false }
        if app == nil || kill(pid, 0) != 0 {
            app = nil
            windows = []
            leave = nil
            inCall = false
            guard let found = AX.teamsPID() else { return false }
            pid = found
            app = AXUIElementCreateApplication(found)
            AXUIElementSetMessagingTimeout(app!, 0.5) // a busy Teams mustn't hang this
        }
        // In a call this is all there is to read.
        if let leave, AX.string(leave, "AXDOMIdentifier") == Self.leaveButton { return false }
        // No answer (Teams is busy) isn't the same as no windows: change nothing.
        guard let now = AX.attribute(app!, kAXWindowsAttribute) as? [AXUIElement] else { return false }
        leave = nil
        windows.removeAll { old in !now.contains { CFEqual($0, old.element) } }
        for element in now where !windows.contains(where: { CFEqual($0.element, element) }) {
            windows.append(Window(element: element))
        }
        var opened = false
        for i in windows.indices
        where windows[i].joined || windows[i].called || -windows[i].since.timeIntervalSinceNow < Self.searchFor {
            guard let button = Self.button(windows[i].element, depth: 0) else { continue }
            if AX.string(button, "AXDOMIdentifier") == Self.leaveButton {
                windows[i].called = true
                leave = button
            } else if !windows[i].joined {
                windows[i].joined = true
                opened = true
            }
        }
        inCall = leave != nil
        return opened
    }

    private static func button(_ e: AXUIElement, depth: Int) -> AXUIElement? {
        guard depth <= 60 else { return nil }
        let id = AX.string(e, "AXDOMIdentifier")
        if id == joinButton || id == leaveButton { return e }
        for child in AX.children(e) {
            if let found = button(child, depth: depth + 1) { return found }
        }
        return nil
    }
}
