import EngineC
import Foundation

/// A problem in words the user can read.
struct EngineError: LocalizedError, Equatable {
    var status: Int
    var detail: String
    var errorDescription: String? { detail }

    /// The database stopped or cannot be used.
    var isUnavailable: Bool { status == 503 }
}

/// The Rust core, running inside this app.
struct Engine: Sendable {
    // Rust keeps the engine until the app quits, and every function accepts any thread.
    nonisolated(unsafe) private let pointer: OpaquePointer

    private final class Waiting<Value: Sendable>: Sendable {
        let continuation: CheckedContinuation<Value, any Error>
        init(_ continuation: CheckedContinuation<Value, any Error>) { self.continuation = continuation }
    }

    static func open(environmentFile: String?, values: [String: String]) async throws -> Engine {
        let config = try JSONEncoder().encode(Configuration(env_file: environmentFile, values: values))
        return try await withCheckedThrowingContinuation { continuation in
            let context = Unmanaged.passRetained(Waiting(continuation)).toOpaque()
            ib_open(String(decoding: config, as: UTF8.self), context) { context, engine, problem in
                let waiting = Unmanaged<Waiting<Engine>>.fromOpaque(context!).takeRetainedValue()
                if let engine {
                    waiting.continuation.resume(returning: Engine(pointer: engine))
                } else {
                    let detail = problem.map { String(cString: $0) } ?? "IntelliBot could not start."
                    waiting.continuation.resume(throwing: EngineError(status: 503, detail: detail))
                }
            }
        }
    }

    private struct Configuration: Encodable {
        var env_file: String?
        var values: [String: String]
    }

    /// Ask the core, for example `call("analyses.get", ["id": 47])`.
    func call<Answer: Decodable & Sendable>(
        _ method: String, _ params: [String: Parameter?] = [:]
    ) async throws -> Answer {
        let sent = try JSONEncoder().encode(params.compactMapValues { $0 })
        let reply: Data = try await withCheckedThrowingContinuation { continuation in
            let context = Unmanaged.passRetained(Waiting(continuation)).toOpaque()
            ib_call(pointer, method, String(decoding: sent, as: UTF8.self), context) { context, json in
                let waiting = Unmanaged<Waiting<Data>>.fromOpaque(context!).takeRetainedValue()
                waiting.continuation.resume(returning: Data(String(cString: json!).utf8))
            }
        }
        let envelope = try Self.decoder.decode(Envelope<Answer>.self, from: reply)
        if let error = envelope.error { throw EngineError(status: error.status, detail: error.detail) }
        guard let answer = envelope.ok else {
            throw EngineError(status: 500, detail: "IntelliBot returned an empty answer.")
        }
        return answer
    }

    private struct Envelope<Answer: Decodable>: Decodable {
        struct Failure: Decodable {
            var status: Int
            var detail: String
        }
        var ok: Answer?
        var error: Failure?
    }

    static let decoder: JSONDecoder = {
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
enum Parameter: Encodable, Sendable, ExpressibleByStringLiteral, ExpressibleByIntegerLiteral,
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

/// JSON without a fixed shape, such as the details of a ledger row.
enum JSONValue: Decodable, Sendable, Equatable {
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

    /// The decoder turns `reason_codes` into `reasonCodes` here too.
    subscript(key: String) -> JSONValue? {
        if case .object(let values) = self { values[key] } else { nil }
    }
    var text: String? { if case .text(let value) = self { value } else { nil } }
    var number: Double? { if case .number(let value) = self { value } else { nil } }
    var list: [JSONValue] { if case .list(let values) = self { values } else { [] } }
}
