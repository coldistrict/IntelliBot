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

    func change(_ edit: (inout Value) -> Void) {
        guard var value else { return }
        edit(&value)
        self.value = value
    }

    func clear() {
        latest += 1
        (value, problem, updated, isLoading) = (nil, nil, nil, false)
    }
}

/// Run `work` when the screen appears, when `id` changes, on Reload, and after each `seconds`.
/// Hidden or minimized windows do not refresh.
private struct Refreshing<ID: Hashable>: ViewModifier {
    let id: ID
    let seconds: Double?
    let work: @MainActor () async -> Void
    @Environment(AppModel.self) private var app

    func body(content: Content) -> some View {
        content.task(id: [AnyHashable(id), AnyHashable(app.reloads)]) {
            await work()
            while let seconds, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(seconds))
                if !Task.isCancelled, NSApp.occlusionState.contains(.visible) { await work() }
            }
        }
    }
}

extension View {
    func refreshing(
        _ id: some Hashable, every seconds: Double? = nil, _ work: @escaping @MainActor () async -> Void
    ) -> some View {
        modifier(Refreshing(id: id, seconds: seconds, work: work))
    }
}

/// A search field that Find… (⌘F) reaches.
private struct Searching: ViewModifier {
    @Binding var text: String
    let prompt: String
    @Environment(AppModel.self) private var app
    @FocusState private var isFocused: Bool

    func body(content: Content) -> some View {
        content
            .searchable(text: $text, prompt: prompt)
            .searchFocused($isFocused)
            .onChange(of: app.searches) { isFocused = true }
    }
}

extension View {
    /// Whether there is room for every column of a table.
    func noticesRoom(_ isWide: Binding<Bool>, from width: CGFloat) -> some View {
        // Measure the space on offer. The content must not change the answer, or it could flip back and forth.
        frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
            .onGeometryChange(for: Bool.self) { $0.size.width >= width } action: { isWide.wrappedValue = $0 }
    }

    func searching(_ text: Binding<String>, prompt: String) -> some View { modifier(Searching(text: text, prompt: prompt)) }
}
