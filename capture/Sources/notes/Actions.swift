import Foundation

/// The notes' action items (`- [ ] **Owner**: task (due) [00:12:40]`) when the
/// notes are written again: what was ticked off in the old ones stays ticked.
/// Ticking itself is the app's (crates/store/src/actions.rs), in the meeting file.
enum Actions {
    struct Item {
        /// Its line in the notes.
        var line: Int
        var done: Bool
        var owners: Set<String>
        var words: Set<String>
        var at: [Int]
    }

    /// `notes` with the items ticked that `old` (an earlier version of the same
    /// meeting's notes) has ticked. Claude words a task differently each time,
    /// so it's matched on its words, owner and timestamp, and each ticked item
    /// ticks one at most. One with no good match is left out: an action shown
    /// again is better than one wrongly hidden.
    static func carry(from old: String, to notes: String) -> String {
        let done = items(old).filter(\.done)
        guard !done.isEmpty else { return notes }
        let new = items(notes)
        var pairs: [(score: Double, old: Int, new: Int)] = []
        for (i, a) in done.enumerated() {
            for (j, b) in new.enumerated() {
                if let score = match(a, b) { pairs.append((score, i, j)) }
            }
        }
        pairs.sort { ($0.score, $1.old, $1.new) > ($1.score, $0.old, $0.new) }
        var lines = notes.components(separatedBy: "\n")
        var usedOld = Set<Int>(), usedNew = Set<Int>()
        for p in pairs where !usedOld.contains(p.old) && !usedNew.contains(p.new) {
            usedOld.insert(p.old)
            usedNew.insert(p.new)
            let line = new[p.new].line
            if let box = lines[line].range(of: "[ ]") { lines[line].replaceSubrange(box, with: "[x]") }
        }
        return lines.joined(separator: "\n")
    }

    /// How alike two items are, or nil when they aren't the same task.
    static func match(_ a: Item, _ b: Item) -> Double? {
        let placeholder = { (o: String) in o == "me" || o == "others" || o.hasPrefix("speaker ") }
        guard !a.owners.isDisjoint(with: b.owners) || a.owners.contains(where: placeholder) || b.owners.contains(where: placeholder),
              !a.words.isEmpty, !b.words.isEmpty else { return nil }
        let alike = 2 * Double(a.words.intersection(b.words).count) / Double(a.words.count + b.words.count)
        let together = a.at.contains { t in b.at.contains { abs($0 - t) <= 10 } }
        guard alike >= (together ? 0.25 : 0.5) else { return nil }
        return alike + (together ? 1 : 0)
    }

    static func items(_ notes: String) -> [Item] {
        notes.components(separatedBy: "\n").enumerated().compactMap { i, line in
            guard let m = line.firstMatch(of: #/^\s*[-*] \[([ xX])\]\s*\*\*([^*]+)\*\*\s*:?(.*)$/#) else { return nil }
            let owners = fold(String(m.2)).replacingOccurrences(of: " and ", with: ",")
                .split(whereSeparator: { ",&/+:".contains($0) })
                .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            let text = String(m.3)
            let times = text.matches(of: #/\[(?:(\d\d):)?(\d\d):(\d\d)\]/#)
                .map { (Int($0.1 ?? "0") ?? 0) * 3600 + (Int($0.2) ?? 0) * 60 + (Int($0.3) ?? 0) }
            let words = fold(text.replacing(#/\[[\d:]+\]/#, with: " "))
                .split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init)
                .filter { $0.count > 2 && !common.contains($0) }
            return Item(line: i, done: m.1 != " ", owners: Set(owners), words: Set(words), at: times)
        }
    }

    private static let common: Set<String> = ["the", "and", "for", "with", "from", "that", "this", "into", "about"]

    private static func fold(_ s: String) -> String {
        s.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).lowercased()
    }
}
