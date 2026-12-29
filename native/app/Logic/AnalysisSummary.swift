import Foundation

/// One analysis as lists show it.
struct AnalysisSummary: Decodable, Identifiable, Sendable, Hashable {
    enum Status: String, Decodable { case queued, running, complete, failed }
    enum Quality: String, Decodable { case unknown, clean, warning, invalid }
    enum Input: String, Decodable { case marketUrl = "market_url", marketId = "market_id", claim = "custom_claim" }

    var id: Int
    var inputType: Input
    var inputText: String
    var marketId: Int?
    var marketTitle: String?
    var templateSelected: Template?
    var status: Status
    var errorMessage: String?
    var startedAt: Date?
    var completedAt: Date?
    var updatedAt: Date
    var forecastYes: Double?
    var marketPrior: Double?
    var latestConfidenceLabel: String?
    var latestRecommendationLabel: String?
    var qualitativeLabel: String?
    var progressPercent: Int?
    var currentStageLabel: String?
    var qualityState: Quality
    var qualityReasons: [JSONValue]
    var journalEventCount: Int
    var estimatedCostUsd: Double
    var marketMatchConfidence: String?

    /// The question. Someone who gives a market's number or address learns it once the market is found.
    var title: String {
        if let marketTitle { return marketTitle }
        if inputType == .claim { return inputText }
        if isActive { return "Loading the market…" }
        return inputType == .marketId ? "Market \(inputText)" : inputText
    }
    var isActive: Bool { status == .queued || status == .running }
    var isInvalid: Bool { qualityState == .invalid }

    var statusText: String { status == .complete && isInvalid ? "Invalid" : status.rawValue.capitalized }
    var statusTone: Tone { isActive ? .caution : status == .complete && !isInvalid ? .good : .bad }

    var note: String {
        var parts: [String] = []
        if isActive {
            parts.append("\(currentStageLabel ?? "Queued") · \(progressPercent ?? 0)%")
        } else {
            parts.append(isInvalid ? "Insufficient evidence" : templateSelected?.title ?? "Analysis")
        }
        if journalEventCount > 0 { parts.append("Journaled") }
        if qualityState == .warning { parts.append("Review notes") }
        return parts.joined(separator: " · ")
    }
}

struct AnalysisList: Decodable, Sendable {
    var items: [AnalysisSummary]
    var total: Int
    var statusCounts: [String: Int]
}

/// What starting or repeating an analysis answers.
struct QueuedAnalysis: Decodable, Sendable {
    var request: AnalysisSummary
}

enum Template: String, Decodable, CaseIterable, Identifiable, Sendable {
    case officialEvent = "official_event", macroPolicy = "macro_policy", legalCase = "legal_case"
    case narrative = "narrative_manual", general = "generic_manual"

    var id: Self { self }
    var title: String {
        switch self {
        case .officialEvent: "Official event"
        case .macroPolicy: "Macro policy"
        case .legalCase: "Legal case"
        case .narrative: "Narrative"
        case .general: "General"
        }
    }
    var symbol: String {
        switch self {
        case .officialEvent: "building.columns"
        case .macroPolicy: "scroll"
        case .legalCase: "scalemass"
        case .narrative: "bubble.left.and.bubble.right"
        case .general: "doc.text"
        }
    }
}
