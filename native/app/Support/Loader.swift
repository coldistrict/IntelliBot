import SwiftUI

/// Loads one answer and keeps it fresh. The last good answer stays on screen during a refresh
/// or after an error, but never carries over to another question.
@Observable @MainActor
final class Loader<Value: Sendable> {
    private(set) var value: Value?
    private(set) var problem: String?
    private(set) var updated: Date?
    private(set) var isLoading = false
    private var latest = 0

    func load(_ work: () async throws -> Value) async {
        latest += 1
        let turn = latest
        isLoading = true
        do {
            let answer = try await work()
            // A slow, older answer must not replace a newer one.
            guard turn == latest, !Task.isCancelled else { return }
            (value, problem, updated) = (answer, nil, .now)
        } catch {
            guard turn == latest, !Task.isCancelled else { return }
            problem = error.localizedDescription
        }
        isLoading = false
    }

    func clear() {
        latest += 1
        (value, problem, updated, isLoading) = (nil, nil, nil, false)
    }
}

extension View {
    /// Run `work` when the screen appears or `id` changes, then again after each `seconds`.
    /// Hidden or minimized windows do not refresh.
    func refreshing<ID: Equatable>(
        _ id: ID, every seconds: Double? = nil, _ work: @escaping @MainActor () async -> Void
    ) -> some View {
        task(id: id) {
            await work()
            while let seconds, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(seconds))
                if !Task.isCancelled, NSApp.occlusionState.contains(.visible) { await work() }
            }
        }
    }
}
