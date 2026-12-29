import SwiftUI

/// The sources of a run, with the passages and facts taken from each.
struct EvidenceView: View {
    let report: Report

    var body: some View {
        let sources = report.sources.filter { !$0.isSocial }
        if sources.isEmpty {
            ContentUnavailableView(
                report.artifact("retrieval")?.label ?? "Sources", systemImage: "doc.text.magnifyingglass",
                description: Text(report.artifact("retrieval")?.note ?? "Sources will appear here once retrieval and grounding finish."))
        } else {
            Page { ForEach(sources) { SourceCard(source: $0, report: report) } }
        }
    }
}

private struct SourceCard: View {
    let source: Report.Source
    let report: Report

    var body: some View {
        let passages = report.passages(of: source)
        let facts = report.factClaims.filter { $0.sourceId == source.id }
        Card {
            HStack(alignment: .firstTextBaseline) {
                Text(source.name).font(.headline).textSelection(.enabled).accessibilityAddTraits(.isHeader)
                Spacer()
                WebLink("Open Source", source.url)
            }
            Text(details).font(.callout).foregroundStyle(.secondary)
            Text(source.text).lineLimit(6).lineSpacing(3).textSelection(.enabled)
            if let reason = source.exclusionReason { Notice(text: "Not used: \(Format.words(reason))", tone: .caution) }
            if !passages.isEmpty {
                Divider()
                DisclosureGroup("Passages, most relevant first (\(passages.count))") {
                    VStack(alignment: .leading, spacing: 14) {
                        ForEach(passages) { passage in
                            item(passage.text, note: "Passage \(passage.passageIndex) · relevance \(Format.decimal(passage.relevanceScore, 2))")
                        }
                    }
                    .padding(.top, 8)
                }
            }
            if !facts.isEmpty {
                Divider()
                DisclosureGroup("Facts taken from it (\(facts.count))") {
                    VStack(alignment: .leading, spacing: 14) {
                        ForEach(facts) { fact in
                            item(fact.normalizedFact, note: "\(Format.sentence(fact.verifierStatus)) · \(Format.words(fact.evidenceRole))"
                                + (fact.exactQuote == fact.normalizedFact ? "" : " · “\(fact.exactQuote)”"))
                                .help(fact.verifierNotes ?? "")
                        }
                    }
                    .padding(.top, 8)
                }
            }
        }
    }

    private var details: String {
        var parts = [source.domain, Format.sentence(source.sourceKind), Format.sentence(source.sourceTier)].compactMap { $0 }
        if let date = source.publishedAt { parts.append(Format.day(date)) }
        if let reading = report.reading(of: source) { parts.append(reading) }
        if source.isPaywalled { parts.append("Paywalled") }
        return parts.joined(separator: " · ")
    }

    private func item(_ text: String, note: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(text).textSelection(.enabled)
            Text(note).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
