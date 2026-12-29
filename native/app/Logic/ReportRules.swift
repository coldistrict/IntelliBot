import Foundation

// What a report may say. An invalid run never shows a forecast.
extension Report {
    var isRunning: Bool { request.isActive }
    var isFailed: Bool { request.status == .failed }
    var isInvalid: Bool { request.isInvalid || latestRun?.qualityState == .invalid }

    /// A forecast that may be shown.
    var forecast: Run? { isInvalid ? nil : latestRun }

    var thesis: String {
        isInvalid ? "Insufficient evidence for a forecast. This run is excluded from the scoreboard."
            : presentation.thesis
    }

    /// The claim as the user wrote it, when the linked market asks it in other words.
    var originalClaim: String? {
        guard request.inputType == .claim, let market else { return nil }
        let claim = latestRun?.marketMatchJson["original_claim"]?.text ?? request.inputText
        return claim == market.title ? nil : claim
    }

    var qualityNotes: String? {
        guard !isInvalid, !request.qualityReasons.isEmpty else { return nil }
        return request.qualityReasons.map { Format.sentence($0["code"]?.text ?? "quality warning") }
            .joined(separator: " · ")
    }

    var started: Date? { request.startedAt ?? latestRun?.createdAt }
    var updated: Date? { lastUpdatedAt ?? progress.lastUpdatedAt }

    /// Shown when there is no market. A running analysis may still find it.
    var marketNote: String {
        guard isRunning else { return "No linked market was used for this run." }
        return progress.stages.first { $0.key == "market_lookup" }?.note ?? "The market appears here when it is found."
    }

    func artifact(_ key: String) -> Artifact? { presentation.artifactStatuses.first { $0.key == key } }

    /// The brief stays hidden until it is written, except when the run has ended without one.
    var briefIsReady: Bool { artifact("brief_generation")?.available == true || !isRunning }

    var recommendationLabel: String? {
        recommendation?.recommendationLabel ?? latestRun?.recommendationLabel ?? request.latestRecommendationLabel
    }

    /// Without a price to compare, only the direction of the estimate can be told.
    var recommendationHeadline: String {
        guard recommendationLabel == "analysis_only" else {
            return recommendationLabel.map(Format.sentence) ?? "Pending"
        }
        switch forecast?.pHat {
        case let p? where p > 0.5: return "Most likely: Yes"
        case let p? where p < 0.5: return "Most likely: No"
        case _?: return "Near coin flip"
        case nil: break
        }
        switch latestRun?.qualitativeLabel ?? request.qualitativeLabel {
        case "leans_yes": return "Most likely: Yes"
        case "leans_no": return "Most likely: No"
        case "mixed": return "Near coin flip"
        default: return "No directional read yet"
        }
    }

    var recommendationNote: String? {
        guard recommendationLabel == "analysis_only" else { return nil }
        if latestRun?.pHat != nil {
            return market != nil ? "This shows the model’s estimate before comparing it with the current price."
                : "This assessment has no linked market price."
        }
        return market != nil ? "The model could not form a directional read from the available evidence yet."
            : "No linked Polymarket market was available, and the available evidence did not form a directional read yet."
    }

    /// Model minus market, when both exist.
    var difference: Double? {
        guard let run = forecast, let p = run.pHat, let prior = run.marketMidProb else { return nil }
        return run.evidenceUpdate ?? p - prior
    }

    /// Shown when the run has no single number.
    var estimateNote: String {
        guard let run = forecast else { return "" }
        if run.pLow != nil, run.pHigh != nil {
            return "This run produced a probability band without a single-point estimate."
        }
        let label = run.qualitativeLabel ?? request.qualitativeLabel
        let parts = [label.map { "Qualitative read: \(Format.words($0))." }, run.numericEstimateReason.map(Format.fullSentence)]
        let note = parts.compactMap { $0 }.joined(separator: " ")
        return note.isEmpty ? "This run stayed qualitative-only." : note
    }

    /// The edge check of a finished run that leans one way.
    var edgeSignal: EdgeSignal? {
        guard request.status == .complete, let run = forecast, let label = recommendationLabel,
            let side = ["lean_yes": Side.yes, "lean_no": .no][label]
        else { return nil }
        let yes = side == .yes
        let conservative = yes ? run.pLow : run.pHigh.map { 1 - $0 }
        let price = yes ? run.yesExecPrice : run.noExecPrice
        let edge = yes ? recommendation?.edgeYes : recommendation?.edgeNo
        let verified =
            price.map { $0 > 0 && $0 < 1 } == true && conservative.map { $0 > 0.5 } == true
            && edge.map { $0 > 0 } == true && ["high", "medium"].contains(run.confidenceLabel)
            && run.pricedInRiskLabel != "high"
        return EdgeSignal(
            status: verified ? .favorable : .noEdge, side: side, conservativeProbability: conservative,
            livePrice: price, edgeAfterBuffer: edge, confidence: run.confidenceLabel, analysisId: request.id,
            analyzedAt: run.createdAt,
            reason: verified
                ? "\(side.title) has verified conservative edge after the 2% execution buffer."
                : "No side has verified research edge in this analysis. Wait, skip it, or refresh the research when conditions change.")
    }

    /// The best passages of a source come first.
    func passages(of source: Source) -> [Passage] {
        passages.filter { $0.sourceId == source.id }
            .sorted { ($1.relevanceScore, $0.passageIndex) < ($0.relevanceScore, $1.passageIndex) }
    }

    /// Take over the progress of a run without asking for the whole report again.
    mutating func apply(_ new: ReportProgress) {
        request = new.request
        progress = new.progress
        presentation.artifactStatuses = new.presentation.artifactStatuses
        lastUpdatedAt = new.lastUpdatedAt
        if artifact("audit")?.available == false { audit = nil }
    }

    /// The run found its market, or a finished stage has results, that this report does not hold yet.
    func isMissingResults(of new: ReportProgress) -> Bool {
        if !new.request.isActive || new.request.marketId != request.marketId { return true }
        return new.presentation.artifactStatuses.filter(\.available).contains { artifact in
            switch artifact.key {
            case "rule_parse": latestRuleParse == nil
            case "retrieval": sources.isEmpty
            case "social_intelligence": socialIntelSummary == nil
            case "factor_mapping", "audit": audit == nil
            case "brief_generation": (latestRun?.finalSummary ?? "").isEmpty
            default: false
            }
        }
    }
}

extension Report.SocialSummary {
    /// What the crowd was allowed to do to the forecast.
    var crowdEffect: String {
        if broadPostsSampled <= 0 { return "No crowd signal" }
        return switch consensusLabel {
        case "bullish": "Capped Yes nudge"
        case "bearish": "Capped No nudge"
        default: "Uncertainty only"
        }
    }
}

/// The scores a model puts in front of its reasons, separated from the reasons.
func splitEvidence(_ title: String) -> (scores: String?, text: String) {
    guard let match = title.firstMatch(
        of: /^Model adjudication average: (direction [+−-]?[\d.]+, relevance [\d.]+, reliability [\d.]+)\. (.+)/
            .dotMatchesNewlines())
    else { return (nil, title) }
    let scores = String(match.1)
    return (scores.prefix(1).uppercased() + scores.dropFirst(), String(match.2))
}

extension Report {
    /// `110 words read, trafilatura`
    func reading(of source: Source) -> String? {
        guard let document = documents.first(where: { $0.sourceId == source.id }) else { return nil }
        return Format.count(document.wordCount, "word") + " read" + (document.extractor.map { ", \(Format.words($0))" } ?? "")
    }
}

extension Report.Source {
    /// The excerpt without the empty lines a web page leaves behind.
    var text: String {
        excerpt.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            .joined(separator: "\n")
    }
}
