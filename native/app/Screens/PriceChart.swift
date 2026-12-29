import Charts
import SwiftUI

/// The Yes price over time. Move the pointer over it, or focus it and use the arrow keys.
struct PriceChart: View {
    let market: Market
    let engine: Engine
    /// The market was loaded again.
    let updated: Date?
    @State private var range = PriceRange.week
    @State private var history = Loader<[PricePoint]>()
    @State private var shown: Question?
    @State private var cursor: Int?
    @FocusState private var isFocused: Bool

    private struct Question: Hashable {
        var token: String?
        var range: PriceRange
        var updated: Date?
        func asksSame(as other: Self?) -> Bool { token == other?.token && range == other?.range }
    }

    var body: some View {
        let points = history.value ?? []
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(Format.percent(market.yes)).font(.system(size: 32, weight: .bold)).foregroundStyle(.tint).monospacedDigit()
                Text("Yes").foregroundStyle(.secondary)
                if points.count > 1 {
                    let change = points.last!.price - points[0].price
                    Badge(Format.change(change), Tone(change)).help("Change of the Yes price over the shown period")
                }
                Spacer()
                Picker("Period", selection: $range) {
                    ForEach(PriceRange.allCases) { Text($0.title).tag($0).accessibilityLabel($0.spokenTitle) }
                }
                .pickerStyle(.segmented).labelsHidden().fixedSize()
            }
            if history.problem != nil, points.count > 1 {
                Notice(text: "These are earlier prices.", tone: .caution) { await load() }
            }
            Group {
                if points.count > 1 {
                    chart(points)
                } else if history.isLoading || shown == nil {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ContentUnavailableView {
                        Label("No Prices", systemImage: "chart.xyaxis.line")
                    } description: {
                        Text(history.problem ?? "There is no price history for this period.")
                    } actions: {
                        if history.problem != nil { Button("Try Again") { Task { await load() } } }
                    }
                }
            }
            .frame(minHeight: 230)
        }
        .refreshing(question, load)
    }

    private var question: Question { Question(token: market.yesTokenId, range: range, updated: updated) }

    private func load() async {
        let question = question
        if !question.asksSame(as: shown) {
            history.clear()
            cursor = nil
        }
        shown = question
        await history.load {
            guard let token = question.token, market.cachedAt == nil else { return [] }
            return try await engine.call("markets.history", ["token_id": .text(token), "interval": .text(question.range.rawValue)])
        }
    }

    private func chart(_ points: [PricePoint]) -> some View {
        let scale = priceScale(points.map(\.price))
        let marked = cursor.map { points[min($0, points.count - 1)] }
        return Chart {
            ForEach(points, id: \.observedAt) { point in
                AreaMark(x: .value("Time", point.observedAt), yStart: .value("Yes", scale.range.lowerBound), yEnd: .value("Yes", point.price))
                    .foregroundStyle(.linearGradient(colors: [.accentColor.opacity(0.22), .accentColor.opacity(0.02)], startPoint: .top, endPoint: .bottom))
                    .accessibilityHidden(true)
                LineMark(x: .value("Time", point.observedAt), y: .value("Yes", point.price))
                    .foregroundStyle(Color.accentColor)
                    .accessibilityLabel(Format.moment(point.observedAt))
                    .accessibilityValue("\(Format.percent(point.price)) Yes")
            }
            if let point = marked ?? points.last {
                PointMark(x: .value("Time", point.observedAt), y: .value("Yes", point.price)).foregroundStyle(Color.accentColor)
                    .accessibilityHidden(true)
            }
            if let marked {
                RuleMark(x: .value("Time", marked.observedAt))
                    .foregroundStyle(.secondary)
                    .lineStyle(StrokeStyle(lineWidth: 1, dash: [3]))
                    .annotation(position: .top, overflowResolution: .init(x: .fit(to: .chart), y: .fit(to: .chart))) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(marked.observedAt, format: .dateTime.month(.abbreviated).day().hour().minute()).foregroundStyle(.secondary)
                            Text("Yes \(Format.percent(marked.price))").fontWeight(.semibold)
                        }
                        .font(.caption)
                        .padding(8)
                        .background(.regularMaterial, in: .rect(cornerRadius: 8))
                    }
                    .accessibilityHidden(true)
            }
        }
        .chartYScale(domain: scale.range)
        .chartXScale(domain: points[0].observedAt...points.last!.observedAt)
        .chartYAxis {
            AxisMarks(position: .leading, values: Array(stride(from: scale.range.lowerBound, through: scale.range.upperBound + scale.step / 2, by: scale.step))) { value in
                AxisGridLine()
                AxisValueLabel(Format.axisPercent(value.as(Double.self) ?? 0))
            }
        }
        .chartOverlay { proxy in
            GeometryReader { space in
                Rectangle().fill(.clear).contentShape(.rect)
                    .onContinuousHover { phase in
                        guard case .active(let place) = phase, let frame = proxy.plotFrame,
                            let date: Date = proxy.value(atX: place.x - space[frame].minX)
                        else { return cursor = nil }
                        cursor = points.indices.min { distance(points[$0], date) < distance(points[$1], date) }
                    }
            }
        }
        .focusable()
        .focused($isFocused)
        .onKeyPress(keys: [.leftArrow, .rightArrow, .home, .end]) { press in
            let last = points.count - 1, now = cursor ?? last
            cursor = switch press.key {
            case .home: 0
            case .end: last
            default: max(0, min(last, now + (press.key == .leftArrow ? -1 : 1)))
            }
            return .handled
        }
        .onChange(of: isFocused) { if !isFocused { cursor = nil } }
        .accessibilityLabel("Yes price, \(range.spokenTitle)")
    }

    private func distance(_ point: PricePoint, _ date: Date) -> TimeInterval { abs(point.observedAt.timeIntervalSince(date)) }
}
