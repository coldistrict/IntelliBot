import SwiftUI

struct BriefView: View {
    let report: Report
    let inspect: (Int) -> Void
    let rerun: () -> Void
    @Environment(AppModel.self) private var app

    var body: some View {
        Page {
            header
            if report.isRunning { ProgressCard(report: report) }
            if report.isFailed { failure }
            if report.isInvalid { invalid } else if !report.isRunning || report.forecast?.pHat != nil {
                ForecastCard(report: report)
            }
            if let signal = report.edgeSignal {
                Card { EdgeSignalView(signal: signal, priceLabel: "Price at analysis", showsLink: false) }
            }
            meaning
            social
            Columns(minimum: 340, spacing: 18) {
                market
                rules
            }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 10) {
            Wrap {
                Badge(report.request.statusText, report.request.statusTone)
                if let template = report.request.templateSelected { Badge(template.title) }
                switch report.isInvalid ? .invalid : report.request.qualityState {
                case .clean: Badge("Clean run", .good)
                case .warning: Badge("Review notes", .caution)
                case .invalid: EmptyView()
                case .unknown: if !report.isRunning { Badge("Quality unknown") }
                }
                if let match = report.request.marketMatchConfidence { Badge("Match: \(Format.words(match))") }
            }
            Text(report.presentation.headline).font(.title.weight(.semibold)).textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            Text(report.thesis).font(.title3).foregroundStyle(.secondary).textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            if let claim = report.originalClaim {
                Text("**Original claim:** \(claim)").foregroundStyle(.secondary).textSelection(.enabled)
            }
            if let notes = report.qualityNotes { Notice(text: notes, tone: .caution) }
            HStack(spacing: 14) {
                Text("Updated \(Format.moment(report.updated))")
                elapsed
                if !report.isRunning && !report.isFailed {
                    Text("Model cost \(Format.money(report.request.estimatedCostUsd, digits: 4))")
                        .help("Estimated from recorded model calls. Separate search charges may apply.")
                }
            }
            .font(.callout)
            .foregroundStyle(.secondary)
        }
        .padding(.bottom, 4)
    }

    @ViewBuilder private var elapsed: some View {
        if let start = report.started {
            if let end = report.request.completedAt {
                Text("Took \(Format.duration(end.timeIntervalSince(start)))")
            } else {
                TimelineView(.periodic(from: .now, by: 1)) { now in
                    Text("Running for \(Format.duration(now.date.timeIntervalSince(start)))").monospacedDigit()
                }
            }
        }
    }

    private var failure: some View {
        Card("This run failed before completing") {
            Text(report.request.errorMessage ?? "The run stopped before completion.").textSelection(.enabled)
            Button("Run Again", action: rerun)
        }
    }

    private var invalid: some View {
        Card("No forecast") {
            Text("The run found no usable external sources. The journal and calculation details are still available.")
                .foregroundStyle(.secondary)
            SettingsLink { Text("Check Provider Connections…") }
        }
    }

    // MARK: Meaning

    private var meaning: some View {
        let brief = report.presentation.briefSections
        return Card("What this means") {
            if report.isInvalid {
                Text("There is no reading of this question, because the run could not use any outside source.").foregroundStyle(.secondary)
            } else if report.briefIsReady {
                Text(brief.whatItMeans).lineSpacing(3).textSelection(.enabled)
            } else {
                Placeholder(
                    title: "The brief is not written yet",
                    note: report.artifact("brief_generation")?.note ?? "It appears here when the last stage finishes.")
            }
            Divider()
            Columns(minimum: 300, spacing: 28) {
                evidence("Why yes", brief.whyYes, side: "Yes")
                evidence("Why no", brief.whyNo, side: "No")
            }
            Divider()
            DisclosureGroup {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(brief.context, id: \.self) { EvidenceRow(item: $0, inspect: inspect) }
                    if brief.context.isEmpty {
                        Placeholder(
                            title: "No context",
                            note: pending ?? (report.isFailed ? "The run stopped before contextual evidence was assembled."
                                : "No contextual-only evidence was stored for this run."))
                    }
                }
                .padding(.top, 10)
            } label: {
                Text("Context, not scored (\(brief.context.count))").fontWeight(.medium)
            }
            Divider()
            Text("Why this could be wrong").fontWeight(.medium).accessibilityAddTraits(.isHeader)
            Text(brief.caveats).foregroundStyle(.secondary).lineSpacing(3).textSelection(.enabled)
        }
    }

    private var pending: String? {
        report.isRunning ? report.artifact("factor_mapping")?.note ?? "It appears here when the evidence is scored." : nil
    }

    private func evidence(_ title: String, _ items: [Report.Presentation.Evidence], side: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).fontWeight(.medium).accessibilityAddTraits(.isHeader)
            ForEach(items, id: \.self) { EvidenceRow(item: $0, inspect: inspect) }
            if items.isEmpty {
                Text(pending ?? (report.isFailed ? "The run stopped before evidence for \(side) could be scored. Run it again to complete it."
                    : "This run found no scored evidence for \(side)."))
                    .font(.callout).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    // MARK: Social

    private var social: some View {
        Card("Social signal") {
            if let summary = report.socialIntelSummary {
                Text("\(Format.sentence(summary.consensusLabel)) with \(Format.words(summary.consensusStrength)) conviction, \(Format.words(summary.narrativePhase)) phase")
                    .font(.title3.weight(.medium))
                Text(summary.summary).foregroundStyle(.secondary).lineSpacing(3).textSelection(.enabled)
                Columns(minimum: 150) {
                    Figure("Posts sampled", "\(summary.broadPostsSampled)")
                    Figure("Trusted accounts", "\(summary.trustedAccountsCount)")
                    Figure("Effect on the forecast", summary.crowdEffect)
                }
                if !summary.keyThemes.isEmpty { Wrap { ForEach(summary.keyThemes, id: \.self) { Badge($0) } } }
                let posts = report.trustedSocialSources.sorted { ($0.publishedAt ?? .distantPast) > ($1.publishedAt ?? .distantPast) }
                if posts.isEmpty {
                    Text("No post from a trusted account was kept for this run.").font(.callout).foregroundStyle(.secondary)
                } else {
                    Divider()
                    DisclosureGroup {
                        VStack(alignment: .leading, spacing: 16) { ForEach(posts) { PostRow(post: $0) } }.padding(.top, 10)
                    } label: {
                        Text("Posts from trusted accounts (\(posts.count))").fontWeight(.medium)
                    }
                }
            } else {
                Text(report.artifact("social_intelligence")?.note ?? (report.isRunning ? "It appears here when the X posts are read."
                    : "Live X intelligence was skipped or not available for this run."))
                    .foregroundStyle(.secondary)
            }
        }
    }

    // MARK: Market and rules

    private var market: some View {
        Card("Market") {
            if let market = report.market {
                Text(market.title).fontWeight(.medium).textSelection(.enabled)
                Grid(alignment: .leading, horizontalSpacing: 18, verticalSpacing: 6) {
                    row("Status", Format.sentence(market.status))
                    row("Liquidity", Format.shortMoney(market.liquidity))
                    row("Spread", Format.percent(market.spread))
                    row("Ends", Format.day(market.expiryAt))
                }
                HStack(spacing: 16) {
                    Button("Open Market") { app.open(.market(market.polymarketId)) }
                    WebLink("Polymarket", market.url)
                }
            } else {
                Text("No linked market was used for this run.").foregroundStyle(.secondary)
            }
        }
    }

    private var rules: some View {
        Card("How the question was read") {
            if let rules = report.latestRuleParse {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 18, verticalSpacing: 8) {
                    row("Template", Format.sentence(rules.templateDetected))
                    row("Claim family", Format.sentence(rules.claimFamily))
                    row("Yes if", rules.yesCondition)
                    row("No if", rules.noCondition)
                    if let deadline = rules.deadlineText { row("Deadline", deadline) }
                    row("Clarity", Format.decimal(rules.clarityScore, 2))
                    row("Resolution risk", Format.decimal(rules.resolutionRisk, 2))
                }
            } else {
                Text(report.artifact("rule_parse")?.note ?? "The parsed question will appear here.").foregroundStyle(.secondary)
            }
        }
    }

    private func row(_ label: String, _ value: String) -> some View {
        GridRow {
            Text(label).foregroundStyle(.secondary).gridColumnAlignment(.leading)
            Text(value).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct EvidenceRow: View {
    let item: Report.Presentation.Evidence
    let inspect: (Int) -> Void

    var body: some View {
        let (scores, text) = splitEvidence(item.title)
        VStack(alignment: .leading, spacing: 4) {
            Text(text).lineLimit(5).textSelection(.enabled).help(text)
            Text([scores, item.note].compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary)
            if let id = item.factorId {
                Button("Show in Calculation") { inspect(id) }.buttonStyle(.link).font(.caption)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct PostRow: View {
    let post: Report.Source

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(post.metadataJson["display_name"]?.text ?? post.title ?? "Trusted account").fontWeight(.medium)
                if let handle = post.handle { Text("@\(handle)").foregroundStyle(.secondary) }
                Spacer()
                Text(Format.moment(post.publishedAt)).font(.caption).foregroundStyle(.secondary)
            }
            Text(post.excerpt).textSelection(.enabled)
            reason("Why trusted", "trust_reason")
            reason("Why relevant", "relevance_reason")
            HStack(spacing: 14) {
                Text(Format.sentence(post.sourceTier))
                if let trust = post.metadataJson["trust_confidence"]?.number { Text("\(Format.wholePercent(trust)) trust confidence") }
                WebLink("Open Post", post.url)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder private func reason(_ title: String, _ key: String) -> some View {
        if let text = post.metadataJson[key]?.text {
            Text("**\(title):** \(text)").font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
        }
    }
}

/// What a running analysis has done, and what comes next.
struct ProgressCard: View {
    let report: Report

    var body: some View {
        Card {
            ProgressView(value: Double(report.progress.percentComplete), total: 100) {
                HStack {
                    Text(report.progress.currentLabel ?? "Running").font(.headline)
                    Spacer()
                    Text("\(report.progress.percentComplete)%").monospacedDigit().foregroundStyle(.secondary)
                }
            }
            Text(report.progress.currentNote ?? "Waiting for the next stage.").font(.callout).foregroundStyle(.secondary)
            Columns(minimum: 200, spacing: 8) {
                ForEach(report.presentation.artifactStatuses) { artifact in
                    HStack(spacing: 6) {
                        StageIcon(status: artifact.status)
                        Text(artifact.label).foregroundStyle(artifact.available ? .primary : .secondary)
                    }
                    .font(.callout)
                    .accessibilityElement(children: .combine)
                }
            }
        }
    }
}

struct StageIcon: View {
    let status: String

    var body: some View {
        Group {
            switch status {
            case "complete": Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
            case "running": ProgressView().controlSize(.mini)
            case "failed": Image(systemName: "xmark.circle.fill").foregroundStyle(.red)
            case "skipped": Image(systemName: "minus.circle").foregroundStyle(.secondary)
            default: Image(systemName: "circle").foregroundStyle(.tertiary)
            }
        }
        .frame(width: 18)
        .accessibilityLabel(status.capitalized)
    }
}
