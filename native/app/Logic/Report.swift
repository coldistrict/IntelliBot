import Foundation

/// Everything the app knows about one analysis. Only the fields a screen shows are read.
struct Report: Decodable, Sendable {
    var request: AnalysisSummary
    var market: SavedMarketDetails?
    var latestRuleParse: RuleParse?
    var latestRun: Run?
    var recommendation: Recommendation?
    var progress: Progress
    var audit: Audit?
    var presentation: Presentation
    var lastUpdatedAt: Date?
    var socialIntelSummary: SocialSummary?
    var sources: [Source]
    var documents: [Document]
    var passages: [Passage]
    var trustedSocialSources: [Source]
    var factClaims: [Fact]
    var reviews: [Review]

    struct Run: Decodable, Sendable {
        var id: Int
        var marketMidProb: Double?
        var yesExecPrice: Double?
        var noExecPrice: Double?
        var pricedInRiskLabel: String?
        var numericEstimateReason: String?
        var qualitativeLabel: String?
        var pHat: Double?
        var pLow: Double?
        var pHigh: Double?
        var confidenceLabel: String
        var recommendationLabel: String
        var finalSummary: String?
        var qualityState: AnalysisSummary.Quality
        var marketMatchJson: JSONValue
        var evidenceUpdate: Double?
        var blindPHat: Double?
        var createdAt: Date
    }

    struct Recommendation: Decodable, Sendable {
        var recommendationLabel: String
        var edgeYes: Double?
        var edgeNo: Double?
    }

    struct RuleParse: Decodable, Sendable {
        var claimFamily: String
        var yesCondition: String
        var noCondition: String
        var deadlineText: String?
        var resolutionDefinition: String?
        var officialResolutionSource: String?
        var ambiguityFlags: [String]
        var clarityScore: Double
        var resolutionRisk: Double
        var templateDetected: String
    }
    struct Source: Decodable, Identifiable, Sendable {
        var id: Int
        var url: String?
        var domain: String?
        var title: String?
        var sourceKind: String
        var sourceTier: String
        var publishedAt: Date?
        var excerpt: String
        var isPaywalled: Bool
        var metadataJson: JSONValue
        var exclusionReason: String?

        var name: String { title ?? domain ?? "Untitled source" }
        var isSocial: Bool { ["manual_social", "live_social"].contains(sourceKind) }
        /// The account behind a post, without the `@`.
        var handle: String? {
            let name = metadataJson["handle"]?.text?.trimmingPrefix { $0 == "@" }.trimmingCharacters(in: .whitespaces)
            return name?.isEmpty == false ? name : nil
        }
    }

    /// What was read of a source.
    struct Document: Decodable, Sendable {
        var sourceId: Int
        var extractor: String?
        var wordCount: Int
    }

    struct Passage: Decodable, Identifiable, Sendable {
        var id: Int
        var sourceId: Int
        var passageIndex: Int
        var relevanceScore: Double
        var text: String
    }

    struct Fact: Decodable, Identifiable, Sendable {
        var id: Int
        var sourceId: Int
        var normalizedFact: String
        var exactQuote: String
        var verifierStatus: String
        var verifierNotes: String?
        var evidenceRole: String
    }

    struct SocialSummary: Decodable, Sendable {
        var consensusLabel: String
        var consensusStrength: String
        var narrativePhase: String
        var summary: String
        var keyThemes: [String]
        var trustedAccountsCount: Int
        var broadPostsSampled: Int
    }

    struct Review: Decodable, Identifiable, Sendable {
        var id: Int
        var decision: String
        var note: String?
        var createdAt: Date
    }

    struct Progress: Decodable, Sendable {
        struct Stage: Decodable, Identifiable, Sendable {
            var key: String
            var label: String
            var description: String
            var status: String
            var note: String?
            var startedAt: Date?
            var completedAt: Date?
            var id: String { key }
        }
        var currentLabel: String?
        var currentNote: String?
        var percentComplete: Int
        var stages: [Stage]
        var lastUpdatedAt: Date?
    }

    /// A part of the report that opens when its stage is done.
    struct Artifact: Decodable, Identifiable, Sendable {
        var key: String
        var label: String
        var status: String
        var note: String?
        var available: Bool
        var id: String { key }
    }

    struct Presentation: Decodable, Sendable {
        struct Evidence: Decodable, Sendable, Hashable {
            var factorId: Int?
            var title: String
            var note: String?
        }
        struct Brief: Decodable, Sendable {
            var whatItMeans: String
            var whyYes: [Evidence]
            var whyNo: [Evidence]
            var context: [Evidence]
            var caveats: String
        }
        var headline: String
        var thesis: String
        var statusNote: String?
        var briefSections: Brief
        var artifactStatuses: [Artifact]
    }
}

struct SavedMarketDetails: Decodable, Sendable {
    var polymarketId: String
    var title: String
    var url: String?
    var liquidity: Double?
    var spread: Double?
    var status: String?
    var expiryAt: Date?
}

/// How the forecast was calculated.
struct Audit: Decodable, Sendable {
    struct Rules: Decodable, Sendable {
        var template: String?
        var yesCondition: String?
        var noCondition: String?
        var resolutionDefinition: String?
    }
    struct Lanes: Decodable, Sendable {
        var official: Int
        var news: Int
        var premium: Int
        var liveSocial: Int
        var manualSocial: Int
        var manualInput: Int
        var contributingSources: Int
    }
    struct Social: Decodable, Sendable { var crowdSignalReason: String? }
    struct Probability: Decodable, Sendable {
        var numericEstimateAvailable: Bool
        var priorProbability: Double?
        var nonSocialEvidence: Double
        var cappedSocialEvidence: Double
        var crowdSignalEvidence: Double
        var totalEvidence: Double
        var pHat: Double?
        var evidenceUpdate: Double?
        var blindPHat: Double?
        var priceHistorySignal: JSONValue
    }
    struct Uncertainty: Decodable, Sendable {
        struct Adjustment: Decodable, Identifiable, Sendable {
            var key: String
            var label: String
            var amount: Double
            var note: String
            var id: String { key }
        }
        var baseUncertainty: Double?
        var adjustments: [Adjustment]
        var totalUncertainty: Double?
        var pLow: Double?
        var pHigh: Double?
    }
    struct Decision: Decodable, Sendable {
        var yesExecPrice: Double?
        var noExecPrice: Double?
        var frictionBuffer: Double?
        var edgeYes: Double?
        var edgeNo: Double?
        var chosenLabel: String?
        var note: String
    }
    struct Confidence: Decodable, Sendable {
        var finalLabel: String?
        var reason: String
    }
    struct Factor: Decodable, Identifiable, Sendable {
        var factorId: Int
        var sourceTitle: String?
        var sourceTier: String?
        var stance: String
        var strength: String
        var evidenceRole: String
        var usedInScoring: Bool
        var exclusionReason: String?
        var directness: String?
        var verifierStatus: String?
        var finalWeight: Double
        var signedContribution: Double
        var rationale: String?
        var id: Int { factorId }
    }

    var ruleInterpretation: Rules
    var sourceLanes: Lanes
    var socialModifier: Social?
    var probability: Probability?
    var uncertainty: Uncertainty?
    var recommendationMath: Decision?
    var confidence: Confidence?
    var factorContributions: [Factor]
}

/// The short answer asked for every two seconds while an analysis runs.
struct ReportProgress: Decodable, Sendable {
    struct Presentation: Decodable, Sendable { var artifactStatuses: [Report.Artifact] }
    var request: AnalysisSummary
    var progress: Report.Progress
    var presentation: Presentation
    var lastUpdatedAt: Date?
}

struct Ledger: Decodable, Sendable {
    struct Event: Decodable, Identifiable, Sendable {
        var id: Int
        var stageKey: String
        var eventKind: String
        var provider: String?
        var model: String?
        var taskName: String?
        var promptVersion: String?
        var resultMode: String
        var cacheHit: Bool
        var attemptCount: Int
        var latencyMs: Int
        var promptTokens: Int
        var completionTokens: Int
        var estimatedCostUsd: Double
        var errorClass: String?
        var detailJson: JSONValue
        var createdAt: Date

        var task: String { Format.sentence(taskName ?? eventKind) }
        var tokens: Int { promptTokens + completionTokens }
        var service: String { [provider, model].compactMap { $0 }.joined(separator: " · ") }
        var result: String {
            cacheHit ? "Cached" : resultMode == "model" ? "Done" : Format.sentence(resultMode)
        }
        var tone: Tone {
            errorClass != nil || resultMode == "failed" ? .bad
                : resultMode == "deterministic_fallback" ? .caution : resultMode == "skipped" ? .plain : .good
        }
    }
    struct Totals: Decodable, Sendable {
        var calls: Int
        var cacheHits: Int
        var tokens: Int
        var estimatedCostUsd: Double
    }
    var calls: [Event]
    var totals: Totals
}

struct JournalEvent: Decodable, Identifiable, Sendable {
    var id: Int
    var eventType: String
    var payloadJson: JSONValue
    var createdAt: Date

    var line: String {
        if eventType == "before" {
            "Before · \(Format.percent(payloadJson["prior_probability"]?.number)) Yes · "
                + Decision.title(payloadJson["intended_action"]?.text)
        } else {
            "After · \(Decision.title(payloadJson["decision"]?.text)) · \(payloadJson["conviction"]?.line ?? "—")/5"
        }
    }
}

struct Journal: Decodable, Sendable { var events: [JournalEvent] }

/// What the user would do. The app itself never places an order.
enum Decision: String, CaseIterable, Identifiable {
    case noBet = "no_bet", yes, no
    var id: Self { self }
    var title: String { self == .noBet ? "No bet" : rawValue.capitalized }
    static func title(_ saved: String?) -> String { saved.flatMap(Self.init)?.title ?? "—" }
}

/// What is typed in the journal and not saved yet. The report keeps it while the journal is hidden.
struct JournalDraft {
    var estimate = "50"
    var intent = Decision.noBet
    var decision = Decision.noBet
    var conviction = 3
    var rationale = ""
    var changed = ""
    var verdict = "approve"
    var note = ""

    var chance: Double? {
        Double(estimate.trimmingCharacters(in: .whitespaces).replacing(",", with: ".")).flatMap { (0...100).contains($0) ? $0 / 100 : nil }
    }
}
