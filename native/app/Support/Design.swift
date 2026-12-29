import SwiftUI

extension Tone {
    var color: Color {
        switch self {
        case .good: .green
        case .bad: .red
        case .caution: .orange
        case .plain: .secondary
        }
    }

    /// The color for text. The plain system colors are too pale on white.
    var textColor: Color { self == .plain ? .secondary : color.mix(with: .primary, by: 0.3) }

    /// Up is good and down is bad. Zero is neither.
    init(_ value: Double?) {
        self = switch value {
        case let value? where value > 0: .good
        case let value? where value < 0: .bad
        default: .plain
        }
    }
}

struct Badge: View {
    let text: String
    var tone = Tone.plain

    init(_ text: String, _ tone: Tone = .plain) { (self.text, self.tone) = (text, tone) }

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
        .accessibilityElement(children: .combine)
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

/// A small label above its value.
struct Figure<Value: View>: View {
    let label: String
    var note: String?
    @ViewBuilder let value: Value

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.subheadline).foregroundStyle(.secondary)
            value
            if let note { Text(note).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

extension Figure where Value == Text {
    init(_ label: String, _ value: String, note: String? = nil) {
        self.init(label: label, note: note) { Text(value).fontWeight(.semibold).monospacedDigit() }
    }

    /// The main number of a screen.
    init(_ label: String, big value: String, tone: Tone = .plain, note: String? = nil) {
        self.init(label: label, note: note) {
            Text(value).font(.system(size: 30, weight: .semibold)).monospacedDigit()
                .foregroundStyle(tone == .plain ? AnyShapeStyle(.primary) : AnyShapeStyle(tone.textColor))
        }
    }
}

/// A part that has nothing to show yet, and why.
struct Placeholder: View {
    let title: String
    let note: String

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).fontWeight(.medium)
            Text(note).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .font(.callout)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A problem inside a screen that still has something to show.
struct Notice: View {
    let text: String
    var tone = Tone.bad
    var retry: (() async -> Void)?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: tone == .bad ? "exclamationmark.triangle.fill" : "info.circle.fill").foregroundStyle(tone.color)
            Text(text).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            if let retry { Button("Try Again") { Task { await retry() } } }
        }
        .font(.callout)
        .padding(12)
        .background(tone.color.opacity(0.1), in: .rect(cornerRadius: 8))
        .accessibilityElement(children: .contain)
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

/// A link that leaves the app. Nothing is shown for an address that is not a web page.
struct WebLink: View {
    let title: String
    let address: String?

    init(_ title: String, _ address: String?) { (self.title, self.address) = (title, address) }

    var body: some View {
        if let url = webAddress(address) {
            Link(destination: url) { Label(title, systemImage: "arrow.up.right") }
                .labelStyle(.titleAndIcon)
                .help(url.absoluteString)
        }
    }
}

/// A scrolling page of readable width.
struct Page<Content: View>: View {
    var width: CGFloat = 960
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) { content }
                .frame(maxWidth: width, alignment: .leading)
                .padding(24)
                .frame(maxWidth: .infinity)
        }
    }
}

/// Equal columns, as many as fit. The rest goes to the next row.
struct Columns: Layout {
    var minimum: CGFloat = 240
    var spacing: CGFloat = 20

    private func count(_ width: CGFloat, _ views: Subviews) -> Int {
        guard width.isFinite else { return max(views.count, 1) }
        return max(1, min(views.count, Int((width + spacing) / (minimum + spacing))))
    }

    private func rows(_ width: CGFloat, _ views: Subviews) -> (column: CGFloat, count: Int, heights: [CGFloat]) {
        let count = count(width, views)
        let column = (width - spacing * CGFloat(count - 1)) / CGFloat(count)
        let heights = stride(from: 0, to: views.count, by: count).map { first in
            views[first..<min(first + count, views.count)]
                .map { $0.sizeThatFits(ProposedViewSize(width: column, height: nil)).height }.max() ?? 0
        }
        return (column, count, heights)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.map { $0.isFinite ? $0 : nil } ?? nil
        let used = width ?? CGFloat(subviews.count) * (minimum + spacing) - spacing
        let heights = rows(used, subviews).heights
        return CGSize(width: used, height: heights.reduce(0, +) + spacing * CGFloat(max(heights.count - 1, 0)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (column, count, heights) = rows(bounds.width, subviews)
        var y = bounds.minY
        for (row, height) in heights.enumerated() {
            for index in row * count..<min((row + 1) * count, subviews.count) {
                let x = bounds.minX + CGFloat(index % count) * (column + spacing)
                subviews[index].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(width: column, height: height))
            }
            y += height + spacing
        }
    }
}

/// Badges that continue on the next line.
struct Wrap: Layout {
    var spacing: CGFloat = 6

    private func positions(_ width: CGFloat, _ views: Subviews) -> (points: [CGPoint], size: CGSize) {
        var points: [CGPoint] = [], x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for view in views {
            let size = view.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width { (x, y, line) = (0, y + line + spacing, 0) }
            points.append(CGPoint(x: x, y: y))
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return (points, CGSize(width: widest, height: y + line))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        positions(proposal.width ?? .infinity, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, point) in zip(subviews, positions(bounds.width, subviews).points) {
            view.place(at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y), proposal: .unspecified)
        }
    }
}
