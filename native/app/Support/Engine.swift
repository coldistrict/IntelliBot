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

    static func open(settingsFile: String, values: [String: String]) async throws -> Engine {
        let config = try JSONEncoder().encode(Configuration(settings_file: settingsFile, values: values))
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
        var settings_file: String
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
        let envelope = try JSONDecoder.engine.decode(Envelope<Answer>.self, from: reply)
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
}
