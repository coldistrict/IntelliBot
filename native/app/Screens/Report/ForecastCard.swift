import SwiftUI

/// The forecast next to the market price. An invalid run never gets this card.
struct ForecastCard: View {
    let report: Report

    var body: some View {
        Card("Forecast") {
            Columns(minimum: 200) {
                estimate
                if let difference = report.difference {
                    Figure("Difference from market", big: Format.points(difference),
                        tone: abs(difference) < 0.005 ? .plain : Tone(difference), note: note(difference))
                    Figure("Market Yes", big: Format.percent(run?.marketMidProb), note: "Midpoint before the evidence was applied.")
                } else {
                    Figure(label: "Difference from market", note: missing) { EmptyView() }
                }
            }
            // Without a forecast the blind read is the only number that the model gives.
            if let run, run.pHat ?? run.pLow ?? run.blindPHat != nil { ForecastScale(run: run) }
            Divider()
            Columns(minimum: 170) {
                Figure("Recommendation", report.recommendationHeadline, note: report.recommendationNote)
                Figure("Confidence", Format.sentence(run?.confidenceLabel ?? "pending"))
                if let risk = run?.pricedInRiskLabel { Figure("Already priced in", "\(Format.sentence(risk)) risk") }
            }
        }
    }

    private var run: Report.Run? { report.forecast }

    @ViewBuilder private var estimate: some View {
        if let run, let p = run.pHat {
            Figure("Model Yes", big: Format.percent(p), note: "No \(Format.percent(1 - p))")
        } else if let run, let low = run.pLow, let high = run.pHigh {
            Figure("Probability range", big: "\(Format.percent(low)) to \(Format.percent(high))", note: report.estimateNote)
        } else {
            Figure("Probability", big: "No estimate", note: report.estimateNote)
        }
    }

    private func note(_ difference: Double) -> String {
        if abs(difference) < 0.005 { return "The model agrees with the market price." }
        return difference > 0 ? "The model finds Yes more likely than the market does."
            : "The model finds Yes less likely than the market does."
    }

    private var missing: String {
        if let prior = run?.marketMidProb {
            return "The market was at \(Format.percent(prior)) Yes, but this run has no point estimate to compare with it."
        }
        return "No linked Polymarket market. There is no price to compare with, and nothing here implies a trade."
    }
}

/// Model, market and blind read on one line from 0% to 100%.
private struct ForecastScale: View {
    let run: Report.Run

    private struct Mark: Identifiable {
        var name: String
        var value: Double
        var color: Color
        var id: String { name }
    }

    private var marks: [Mark] {
        [
            run.marketMidProb.map { Mark(name: "Market", value: $0, color: .secondary) },
            run.blindPHat.map { Mark(name: "Blind read", value: $0, color: .purple) },
            run.pHat.map { Mark(name: "Model", value: $0, color: .accentColor) },
        ].compactMap { $0 }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GeometryReader { space in
                let width = space.size.width
                ZStack(alignment: .leading) {
                    Capsule().fill(.quaternary).frame(height: 6)
                    if let low = run.pLow, let high = run.pHigh, high >= low {
                        Capsule().fill(Color.accentColor.opacity(0.35))
                            .frame(width: max(6, (high - low) * width), height: 6)
                            .offset(x: low * width)
                    }
                    ForEach(marks) { mark in
                        Circle().fill(mark.color).stroke(.background, lineWidth: 2).frame(width: 14, height: 14)
                            .offset(x: min(max(mark.value * width - 7, 0), width - 14))
                            .help("\(mark.name): \(Format.percent(mark.value)) Yes")
                    }
                }
                .frame(maxHeight: .infinity)
            }
            .frame(height: 16)
            Wrap(spacing: 16) {
                ForEach(marks) { mark in
                    HStack(spacing: 5) {
                        Circle().fill(mark.color).frame(width: 8, height: 8)
                        Text("\(mark.name) \(Format.percent(mark.value))")
                    }
                    .help(mark.name == "Blind read" ? "Estimated by the model without seeing the market price." : "")
                }
                if let low = run.pLow, let high = run.pHigh {
                    HStack(spacing: 5) {
                        Capsule().fill(Color.accentColor.opacity(0.35)).frame(width: 14, height: 6)
                        Text("Range \(Format.percent(low)) to \(Format.percent(high))")
                    }
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
    }
}

/// Whether the research found a price edge that survives the costs of trading.
struct EdgeSignalView: View {
    let signal: EdgeSignal
    var priceLabel = "Live price"
    var showsLink = true
    @Environment(AppModel.self) private var app

    var body: some View {
        let hasEdge = signal.status == .favorable
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Badge(signal.status.title, hasEdge ? .good : .plain)
                Spacer()
                if let confidence = signal.confidence { Text("\(Format.sentence(confidence)) confidence").font(.caption).foregroundStyle(.secondary) }
            }
            if hasEdge, let side = signal.side {
                Text("\(side.title) has verified edge").font(.headline)
                Columns(minimum: 130) {
                    Figure("Conservative chance", Format.percent(signal.conservativeProbability))
                    Figure(priceLabel, Format.percent(signal.livePrice))
                    Figure("Edge after buffer", signal.edgeAfterBuffer.map(Format.points) ?? "—")
                }
            } else {
                Text(signal.status == .needsAnalysis ? "No research yet" : "Price edge not verified").font(.headline)
            }
            Text(signal.reason).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            if let checked = signal.analyzedAt { Text("Checked \(Format.moment(checked))").font(.caption).foregroundStyle(.secondary) }
            if showsLink, let id = signal.analysisId { Button("Review the Research") { app.open(.analysis(id)) } }
        }
    }
}
