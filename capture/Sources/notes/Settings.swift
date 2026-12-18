import Foundation

/// `~/Library/Application Support/Minutely/settings.json`, written by the app's
/// Settings window (`crates/store/src/settings.rs` owns the format). The CLI reads
/// it so the terminal and the app agree; env vars still win, and a missing or
/// unreadable file means the defaults.
struct Settings: Decodable {
    var notesFolder: String?
    var userName: String?
    var template: String?
    var model: String?
    /// "Use my calendar". Unset: on when Claude's Microsoft 365 connector is connected.
    var useCalendar: Bool?
    /// "Tell speakers apart" (milestone 6). Unset: on.
    var diarize: Bool?
    /// "Read names from Teams" (milestone 6). Unset: on, once Accessibility is allowed.
    var teamsNames: Bool?
    /// Dictation's vocabulary (milestone 7): names and terms whisper should spell right.
    var dictationVocabulary: [String]?
    /// Claude tidies dictation before it's pasted.
    var dictationPolish: Bool?
    /// Shows what you're saying in the pill as you speak. Unset: on.
    var dictationCaption: Bool?

    static let file = Paths.root.appendingPathComponent("settings.json")

    static let current: Settings = read()

    /// The file as it is now: `notes dictate` runs all day, so it reads it at each dictation.
    static func read() -> Settings {
        guard let data = try? Data(contentsOf: file) else { return Settings() }
        do {
            return try JSONDecoder().decode(Settings.self, from: data)
        } catch {
            eprint("notes: ignoring \(file.path): \(error.localizedDescription)\n")
            return Settings()
        }
    }

    /// A setting's value, or nil when it's blank.
    static func value(_ v: String?) -> String? {
        guard let v = v?.trimmingCharacters(in: .whitespacesAndNewlines), !v.isEmpty else { return nil }
        return v
    }
}
