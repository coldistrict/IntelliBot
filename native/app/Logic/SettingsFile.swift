import Foundation

/// A `.env` file, read by the same rules as the Rust core.
enum SettingsFile {
    static func values(_ text: String) -> [String: String] {
        var values: [String: String] = [:]
        for line in text.split(whereSeparator: \.isNewline) {
            var line = line.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("export ") { line.removeFirst(7) }
            guard !line.hasPrefix("#"), let equals = line.firstIndex(of: "=") else { continue }
            let name = line[..<equals].trimmingCharacters(in: .whitespaces).uppercased()
            values[name] = value(line[line.index(after: equals)...].trimmingCharacters(in: .whitespaces))
        }
        return values
    }

    private static func value(_ text: String) -> String {
        if let quote = text.first, quote == "\"" || quote == "'", let end = text.dropFirst().firstIndex(of: quote) {
            return String(text[text.index(after: text.startIndex)..<end])
        }
        if text.hasPrefix("#") { return "" }
        let note = text.range(of: " #")?.lowerBound ?? text.endIndex
        return text[..<note].trimmingCharacters(in: .whitespaces)
    }

    /// The keys to take from another file: only those without a value yet.
    static func missing(_ names: [String], in current: [String: String], from other: [String: String]) -> [String: String] {
        other.filter { names.contains($0.key) && !$0.value.isEmpty && (current[$0.key] ?? "").isEmpty }
    }

    /// The project a build belongs to. A build from a separate worktree belongs to the main folder.
    static func mainProject(_ folder: String) -> String {
        folder.range(of: "/.claude/worktrees/").map { String(folder[..<$0.lowerBound]) } ?? folder
    }
}
