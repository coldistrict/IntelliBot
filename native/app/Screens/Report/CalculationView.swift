import SwiftUI

/// How the forecast was calculated, from the rules to each scored factor.
struct CalculationView: View {
    let report: Report
    let focus: Int?
    @State private var open: Set<Int> = []

    var body: some View {
        if let audit = report.audit {
            ScrollViewReader { scroll in
                Page {
                    if report.isInvalid {
                        Notice(text: "This run is invalid. Its numbers show what went wrong. They are not a forecast.", tone: .caution)
                    }
                    inputs(audit)
                    uncertainty(audit.uncertainty)
                    recommendation(audit)
                    factors(audit.factorContributions)
                }
                .task(id: focus) {
                    guard let focus else { return }
                    open.insert(focus)
                    // The page needs its layout before it can scroll.
                    try? await Task.sleep(for: .milliseconds(100))
                    withAnimation { scroll.scrollTo(focus, anchor: .top) }
                }
            }
        } else {
            ContentUnavailableView(
                "No Calculation Yet", systemImage: "function",
                description: Text("The details open once the evidence is scored."))
        }
    }

    private func inputs(_ audit: Audit) -> some View {
        Card("Rules and probability") {
            Text(audit.ruleInterpretation.resolutionDefinition ?? "No rule definition stored.").textSelection(.enabled)
            if let math = audit.probability {
                Divider()
                Columns(minimum: 280, spacing: 32) {
                    lines([
                        ("Market prior", Format.percent(math.priorProbability)),
                        ("Evidence outside social media", Format.weight(math.nonSocialEvidence)),
                        ("Social evidence, capped", Format.weight(math.cappedSocialEvidence)),
                        ("Crowd signal", Format.weight(math.crowdSignalEvidence)),
                        ("Total evidence", Format.weight(math.totalEvidence)),
                    ])
                    lines([
                        ("Change from evidence", math.evidenceUpdate.map(Format.weight) ?? "—"),
                        (math.numericEstimateAvailable ? "Model Yes, approved" : "Model Yes, not approved", Format.percent(math.pHat)),
                        ("Model No", Format.percent(math.pHat.map { 1 - $0 })),
                        ("Blind read, without the price", Format.percent(math.blindPHat)),
                    ])
                }
                let notes = [
                    math.priceHistorySignal["reason"]?.text.map { "Market reaction: \($0)" }, audit.socialModifier?.crowdSignalReason,
                ].compactMap { $0 }
                ForEach(notes, id: \.self) { Text($0).font(.callout).foregroundStyle(.secondary).textSelection(.enabled) }
            }
            Divider()
            let lanes = audit.sourceLanes
            Text("Sources by kind").fontWeight(.medium)
            Columns(minimum: 100, spacing: 14) {
                ForEach([
                    ("Official", lanes.official), ("News", lanes.news), ("Premium", lanes.premium),
                    ("Live social", lanes.liveSocial), ("Manual social", lanes.manualSocial), ("Contributing", lanes.contributingSources),
                ], id: \.0) { Figure($0.0, "\($0.1)") }
            }
        }
    }

    private func uncertainty(_ math: Audit.Uncertainty?) -> some View {
        Card("Uncertainty") {
            Columns(minimum: 150) {
                Figure("Base", Format.decimal(math?.baseUncertainty, 4))
                Figure("Total", Format.decimal(math?.totalUncertainty, 4))
                Figure("Range", math?.pLow == nil ? "—" : "\(Format.percent(math?.pLow)) to \(Format.percent(math?.pHigh))")
            }
            let adjustments = math?.adjustments ?? []
            if adjustments.isEmpty { Text("No uncertainty adjustments were stored.").font(.callout).foregroundStyle(.secondary) }
            ForEach(adjustments) { adjustment in
                Divider()
                HStack(alignment: .firstTextBaseline) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(adjustment.label)
                        Text(adjustment.note).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                    }
                    Spacer()
                    Text(Format.weight(adjustment.amount)).monospacedDigit()
                }
            }
        }
    }

    private func recommendation(_ audit: Audit) -> some View {
        let math = audit.recommendationMath
        return Card("Recommendation") {
            Columns(minimum: 150) {
                Figure("Label", Format.sentence(math?.chosenLabel))
                Figure("Confidence", Format.sentence(audit.confidence?.finalLabel))
                Figure("Friction buffer", Format.percent(math?.frictionBuffer))
                Figure("Yes price", Format.percent(math?.yesExecPrice))
                Figure("No price", Format.percent(math?.noExecPrice))
                Figure("Edge Yes / No", [math?.edgeYes, math?.edgeNo].map { $0.map(Format.points) ?? "—" }.joined(separator: " / "))
            }
            ForEach([math?.note, audit.confidence?.reason].compactMap { $0 }, id: \.self) {
                Text($0).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
            }
        }
    }

    private func factors(_ factors: [Audit.Factor]) -> some View {
        Card("Factors (\(factors.count))") {
            if factors.isEmpty { Text("No factors were stored.").foregroundStyle(.secondary) }
            ForEach(factors) { factor in
                if factor.id != factors.first?.id { Divider() }
                FactorRow(factor: factor, isOpen: Binding { open.contains(factor.id) } set: {
                    if $0 { open.insert(factor.id) } else { open.remove(factor.id) }
                })
                .padding(8)
                .background(factor.id == focus ? Color.accentColor.opacity(0.1) : .clear, in: .rect(cornerRadius: 8))
                .padding(-8)
                .id(factor.id)
            }
        }
    }

    private func lines(_ rows: [(String, String)]) -> some View {
        VStack(spacing: 7) {
            ForEach(rows, id: \.0) { row in
                HStack(alignment: .firstTextBaseline) {
                    Text(row.0).foregroundStyle(.secondary)
                    Spacer()
                    Text(row.1).monospacedDigit()
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}

private struct FactorRow: View {
    let factor: Audit.Factor
    @Binding var isOpen: Bool

    var body: some View {
        let (scores, text) = splitEvidence(factor.rationale ?? "No rationale stored.")
        DisclosureGroup(isExpanded: $isOpen) {
            VStack(alignment: .leading, spacing: 10) {
                Text(text).textSelection(.enabled)
                Columns(minimum: 150, spacing: 12) {
                    Figure("Role", Format.sentence(factor.evidenceRole))
                    Figure("Strength", Format.sentence(factor.strength))
                    Figure("Directness", Format.sentence(factor.directness))
                    Figure("Checked", Format.sentence(factor.verifierStatus))
                    Figure("Source tier", Format.sentence(factor.sourceTier))
                    Figure("Weight", Format.decimal(factor.finalWeight, 4))
                }
                ForEach([scores, factor.exclusionReason.map { "Not scored: \($0)" }].compactMap { $0 }, id: \.self) {
                    Text($0).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                }
            }
            .padding(.vertical, 8)
        } label: {
            HStack(spacing: 10) {
                Badge(factor.stance.capitalized, factor.stance == "yes" ? .good : factor.stance == "no" ? .bad : .plain)
                    .frame(width: 68, alignment: .leading)
                VStack(alignment: .leading, spacing: 2) {
                    Text(text).lineLimit(isOpen ? 1 : 2)
                    Text(factor.sourceTitle ?? "Unknown source").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 8)
                Text(factor.usedInScoring ? Format.weight(factor.signedContribution) : "Context")
                    .monospacedDigit()
                    .foregroundStyle(factor.usedInScoring ? .primary : .secondary)
            }
            .contentShape(.rect)
            .onTapGesture { isOpen.toggle() }
        }
    }
}
