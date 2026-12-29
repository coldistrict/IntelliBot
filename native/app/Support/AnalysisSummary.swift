import SwiftUI

/// One analysis as lists show it.
struct AnalysisSummary: Decodable, Identifiable, Sendable, Hashable {
    enum Status: String, Decodable { case queued, running, complete, failed }
    enum Quality: String, Decodable { case unknown, clean, warning, invalid }

    var id: Int
    var inputText: String
    var marketTitle: String?
    var templateSelected: Template?
    var status: Status
    var updatedAt: Date
    var forecastYes: Double?
    var marketPrior: Double?
    var latestConfidenceLabel: String?
    var progressPercent: Int?
    var currentStageLabel: String?
    var qualityState: Quality
    var journalEventCount: Int

    var title: String { marketTitle ?? inputText }
    var isActive: Bool { status == .queued || status == .running }
    var isInvalid: Bool { qualityState == .invalid }

    var statusText: String { status == .complete && isInvalid ? "Invalid" : status.rawValue.capitalized }
    var statusTone: Badge.Tone { isActive ? .caution : status == .complete && !isInvalid ? .good : .bad }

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
