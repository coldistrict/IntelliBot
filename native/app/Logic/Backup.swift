import Foundation

/// The daily copies of the database.
struct Backup: Decodable, Sendable {
    struct Place: Decodable, Sendable {
        var folder: String?
        var copies: Int
        var lastAt: Date?
        var lastAnalyses: Int?

        var last: String {
            guard let lastAt, let lastAnalyses else { return "None yet" }
            let analyses = lastAnalyses == 1 ? "1 analysis" : "\(lastAnalyses) analyses"
            return "\(Format.moment(lastAt)) · \(analyses)"
        }
    }

    var main: Place
    /// Another disk or iCloud Drive, when the user chose one.
    var second: Place?
    var problem: String?
}
