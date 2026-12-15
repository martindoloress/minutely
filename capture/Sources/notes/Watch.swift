import CoreAudio
import Foundation

/// `notes watch`: reports when Teams starts and stops using the microphone, which is
/// how the app knows you've joined a call. It only reads Core Audio's process list
/// (the same one `list-audio-procs` shows), so nothing is recorded and no microphone
/// permission is needed.
///
/// With `--json` it prints a `{"event":"mic","teams":true|false,...}` line at start
/// and on every change, and exits when stdin closes (the app quit). The app decides
/// what a change means (the 2-minute rule and so on); this only reports.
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
            Thread.sleep(forTimeInterval: interval)
        }
    }
}
