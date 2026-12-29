import Foundation

extension JSONDecoder {
    /// Reads the answers of the core.
    static let engine: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        decoder.dateDecodingStrategy = .custom { decoder in
            let text = try decoder.singleValueContainer().decode(String.self)
            if let date = try? Date(text, strategy: .iso8601.time(includingFractionalSeconds: true)) { return date }
            return try Date(text, strategy: .iso8601)
        }
        return decoder
    }()
}

/// A value sent to the core.
enum Parameter: Encodable, Sendable, Equatable, ExpressibleByStringLiteral, ExpressibleByIntegerLiteral,
    ExpressibleByBooleanLiteral {
    case text(String), int(Int), number(Double), flag(Bool)

    init(stringLiteral value: String) { self = .text(value) }
    init(integerLiteral value: Int) { self = .int(value) }
    init(booleanLiteral value: Bool) { self = .flag(value) }

    func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .text(let value): try container.encode(value)
        case .int(let value): try container.encode(value)
        case .number(let value): try container.encode(value)
        case .flag(let value): try container.encode(value)
        }
    }
}

/// JSON without a fixed shape, such as the details of a ledger row. Keys keep their spelling.
enum JSONValue: Decodable, Sendable, Hashable {
    case null, flag(Bool), number(Double), text(String), list([JSONValue]), object([String: JSONValue])

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let value = try? container.decode(Bool.self) {
            self = .flag(value)
        } else if let value = try? container.decode(Double.self) {
            self = .number(value)
        } else if let value = try? container.decode(String.self) {
            self = .text(value)
        } else if let value = try? container.decode([JSONValue].self) {
            self = .list(value)
        } else {
            self = .object(try container.decode([String: JSONValue].self))
        }
    }

    subscript(key: String) -> JSONValue? {
        if case .object(let values) = self { values[key] } else { nil }
    }
    /// Text that is not blank.
    var text: String? {
        if case .text(let value) = self, !value.allSatisfy(\.isWhitespace) { value } else { nil }
    }
    var number: Double? { if case .number(let value) = self { value } else { nil } }

    /// One line for people: `3 items`, `yes`, `0.25`, or the text itself.
    var line: String {
        switch self {
        case .null: "—"
        case .flag(let value): value ? "yes" : "no"
        case .number(let value): value.formatted(.number.precision(.fractionLength(0...4)).grouping(.never))
        case .text(let value): value
        case .list(let values): values.map(\.line).joined(separator: ", ")
        case .object(let values): values.sorted { $0.key < $1.key }.map { "\(Format.words($0.key)): \($0.value.line)" }
            .joined(separator: "; ")
        }
    }
}
