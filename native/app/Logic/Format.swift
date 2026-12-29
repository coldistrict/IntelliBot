import Foundation

/// Numbers and dates as the app writes them. The app is in English, so its numbers are too.
enum Format {
    private static let english = Locale(identifier: "en_US")

    /// `61.8%`, or `54%` when the decimal would be zero. A price never looks settled when it is not.
    static func percent(_ value: Double?) -> String {
        guard let value else { return "—" }
        if value > 0, value < 0.001 { return "<0.1%" }
        if value < 1, value > 0.999 { return ">99.9%" }
        return number(value * 100, 0...1) + "%"
    }

    static func wholePercent(_ value: Double?) -> String { value.map { number($0 * 100, 0...0) + "%" } ?? "—" }

    /// `42.5%` next to a grid line. Small steps need two decimals.
    static func axisPercent(_ value: Double) -> String { number(value * 100, 0...2) + "%" }

    /// `+7.8 pts`, the difference between two probabilities.
    static func points(_ value: Double) -> String { signed(value * 100, 1...1) + " pts" }

    /// `+4.5 pp`, how far a price moved.
    static func change(_ value: Double?) -> String {
        guard let value else { return "—" }
        if value != 0, abs(value) < 0.0005 { return value < 0 ? "−<0.1 pp" : "+<0.1 pp" }
        return signed(value * 100, 0...1) + " pp"
    }

    /// `+0.2000`, a weight in the calculation.
    static func weight(_ value: Double) -> String { signed(value, 4...4) }

    static func decimal(_ value: Double?, _ digits: Int) -> String { value.map { number($0, digits...digits) } ?? "—" }

    /// `$8.1M`, `$324.5K`.
    static func shortMoney(_ value: Double?) -> String {
        guard let value else { return "—" }
        for (size, unit) in [(1e9, "B"), (1e6, "M"), (1e3, "K")] where abs(value) >= size * 0.99995 {
            return "$" + number(value / size, 0...1) + unit
        }
        return "$" + number(value, 0...1)
    }

    static func money(_ value: Double?, digits: Int = 2) -> String {
        value.map { ($0 < 0 ? "−$" : "$") + number(abs($0), digits...digits) } ?? "—"
    }

    static func signedMoney(_ value: Double?) -> String {
        value.map { ($0 > 0 ? "+" : "") + money($0) } ?? "—"
    }

    static func count(_ value: Int, _ noun: String) -> String {
        "\(value.formatted(.number.locale(english))) \(noun)\(value == 1 ? "" : "s")"
    }

    static func day(_ date: Date?) -> String {
        date.map { $0.formatted(.dateTime.month(.abbreviated).day().year()) } ?? "Unknown"
    }

    static func moment(_ date: Date?) -> String {
        date.map { $0.formatted(.dateTime.month(.abbreviated).day().year().hour().minute()) } ?? "Unknown"
    }

    /// `1m 5s`.
    static func duration(_ seconds: TimeInterval) -> String {
        let total = max(0, Int(seconds))
        return total >= 60 ? "\(total / 60)m \(total % 60)s" : "\(total)s"
    }

    /// `official_event` becomes `official event`.
    static func words(_ text: String) -> String { text.replacing("_", with: " ") }

    /// `lean_yes` becomes `Lean yes`.
    static func sentence(_ text: String?) -> String {
        guard let text, let first = text.first else { return "Unavailable" }
        return first.uppercased() + words(text).dropFirst()
    }

    /// `no source found` becomes `No source found.`
    static func fullSentence(_ text: String) -> String {
        text.prefix(1).uppercased() + text.dropFirst() + (text.last.map(".!?".contains) == false ? "." : "")
    }

    /// Rounds as the engine does in its sentences, so that one probability reads the same everywhere.
    private static func number(_ value: Double, _ digits: ClosedRange<Int>) -> String {
        let rounded = Double(String(format: "%.\(digits.upperBound)f", value)) ?? value
        return rounded.formatted(.number.locale(english).precision(.fractionLength(digits)))
    }

    private static func signed(_ value: Double, _ digits: ClosedRange<Int>) -> String {
        let size = number(abs(value), digits)
        if !size.contains(where: { ("1"..."9").contains($0) }) { return size }
        return (value < 0 ? "−" : "+") + size
    }
}

/// How a badge or a number reads: the screens give it a colour.
enum Tone { case good, bad, caution, plain }

/// Only web addresses may leave the app.
func webAddress(_ text: String?) -> URL? {
    guard let text, let url = URL(string: text), ["http", "https"].contains(url.scheme?.lowercased()),
        url.host()?.isEmpty == false
    else { return nil }
    return url
}
