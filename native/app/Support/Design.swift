import SwiftUI

enum Format {
    /// `61.8%`, or `54%` when the decimal would be zero.
    static func percent(_ value: Double?) -> String {
        value.map { $0.formatted(.percent.precision(.fractionLength(0...1))) } ?? "—"
    }

    static func day(_ date: Date) -> String {
        date.formatted(.dateTime.month(.abbreviated).day().year())
    }

    /// `official_event` becomes `official event`.
    static func words(_ text: String) -> String { text.replacing("_", with: " ") }
}

struct Badge: View {
    enum Tone {
        case good, bad, caution, plain
        var color: Color {
            switch self {
            case .good: .green
            case .bad: .red
            case .caution: .orange
            case .plain: .secondary
            }
        }
    }

    let text: String
    var tone = Tone.plain

    var body: some View {
        HStack(spacing: 5) {
            if tone != .plain { Circle().fill(tone.color).frame(width: 6, height: 6) }
            Text(text)
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(tone == .plain ? AnyShapeStyle(.secondary) : AnyShapeStyle(.primary))
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(tone.color.opacity(0.13), in: .capsule)
        .fixedSize()
    }
}

/// A titled block of a report.
struct Card<Content: View>: View {
    var title: String?
    @ViewBuilder let content: Content

    init(_ title: String? = nil, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let title { Text(title).font(.headline).accessibilityAddTraits(.isHeader) }
            content
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: .rect(cornerRadius: 12))
        .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(.separator.opacity(0.6)) }
    }
}

/// What a list or report shows before it has data, or when loading failed.
struct LoadState: View {
    let problem: String?
    var title = "This could not be loaded"
    let retry: () async -> Void

    var body: some View {
        if let problem {
            ContentUnavailableView {
                Label(title, systemImage: "exclamationmark.triangle")
            } description: {
                Text(problem)
            } actions: {
                Button("Try Again") { Task { await retry() } }
            }
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}
