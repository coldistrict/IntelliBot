import Foundation

struct Scoreboard: Decodable, Sendable {
    struct Summary: Decodable, Sendable {
        var resolvedRuns: Int
        var pendingRuns: Int
        var unlinkedRuns: Int
        var scoredRuns: Int
        var avgModelBrier: Double?
        var headToHeadRuns: Int
        var headToHeadModelBrier: Double?
        var headToHeadMarketBrier: Double?
        var directionCalls: Int
        var directionHitRate: Double?
        var tradeCount: Int
        var tradeWins: Int
        var totalPnl: Double
        var roiPerTrade: Double?
        var distinctMarkets: Int
        var publishedForecasts: Int
        var repeatedForecasts: Int
        var unknownForecasts: Int
        var userBeforeRuns: Int
        var avgUserBeforeBrier: Double?
        var userAfterRuns: Int
        var avgUserAfterBrier: Double?
        var blindRuns: Int
        var avgBlindBrier: Double?
        var earlierBlindRuns: Int
        var avgEarlierBlindBrier: Double?
    }
    struct Bucket: Decodable, Identifiable, Sendable {
        var label: String
        var count: Int
        var avgPHat: Double?
        var actualYesRate: Double?
        var id: String { label }
    }
    struct Slice: Decodable, Identifiable, Sendable {
        var key: String
        var resolvedRuns: Int
        var avgModelBrier: Double?
        var directionHitRate: Double?
        var totalPnl: Double
        var id: String { key }
    }
    struct Resolved: Decodable, Identifiable, Sendable {
        var analysisRequestId: Int
        var analysisRunId: Int
        var title: String
        var template: String?
        var recommendationLabel: String?
        var pHat: Double?
        var marketMidProb: Double?
        var outcome: String
        var modelBrier: Double?
        var directionHit: Bool?
        var tradeSide: Side?
        var tradeEntryPrice: Double?
        var tradePnl: Double?
        var isRepeat: Bool
        var id: Int { analysisRunId }
        var note: String {
            ([template, recommendationLabel].map { $0.map(Format.sentence) ?? "—" } + (isRepeat ? ["Repeat"] : []))
                .joined(separator: " · ")
        }
        var trade: String { tradeSide.map { "\($0.title) at \(Format.nearPercent(tradeEntryPrice))" } ?? "—" }
    }
    struct Pending: Decodable, Identifiable, Sendable {
        var analysisRequestId: Int
        var analysisRunId: Int
        var title: String
        var pHat: Double?
        var recommendationLabel: String?
        var marketExpiryAt: Date?
        var isRepeat: Bool
        var expiredUnresolved: Bool
        var id: Int { analysisRunId }
        var note: String {
            (recommendationLabel.map(Format.sentence) ?? "—") + (isRepeat ? " · Repeat" : "")
        }
    }

    var summary: Summary
    var buckets: [Bucket]
    var templateSlices: [Slice]
    var confidenceSlices: [Slice]
    var resolved: [Resolved]
    var pending: [Pending]
}

extension Scoreboard.Summary {
    /// Below this many shared runs, a comparison says nothing.
    static let runsToJudge = 5
    /// Smaller differences are a tie.
    static let tie = 0.01

    var verdict: String {
        guard let model = headToHeadModelBrier, let market = headToHeadMarketBrier else {
            return "Needs resolved runs with a market prior"
        }
        if headToHeadRuns < Self.runsToJudge {
            return "Too few runs to judge: \(headToHeadRuns) of \(Self.runsToJudge) head-to-head runs"
        }
        if abs(market - model) < Self.tie { return "Dead even with the market across \(headToHeadRuns) runs" }
        return market > model ? "Model is beating the market price across \(headToHeadRuns) runs"
            : "Market price is still more accurate across \(headToHeadRuns) runs"
    }

    struct Score: Identifiable {
        enum Who { case model, market, you }
        var label: String
        var who: Who
        var brier: Double?
        var runs: Int
        var id: String { label }
    }

    var scores: [Score] {
        var rows = [
            Score(label: "Model, all forecasts", who: .model, brier: avgModelBrier, runs: scoredRuns),
            Score(label: "Model, blind read", who: .model, brier: avgBlindBrier, runs: blindRuns),
        ]
        if earlierBlindRuns > 0 {
            rows.append(Score(label: "Model, earlier blind read", who: .model, brier: avgEarlierBlindBrier, runs: earlierBlindRuns))
        }
        return rows + [
            Score(label: "Model, head-to-head", who: .model, brier: headToHeadModelBrier, runs: headToHeadRuns),
            Score(label: "Market, head-to-head", who: .market, brier: headToHeadMarketBrier, runs: headToHeadRuns),
            Score(label: "You, before research", who: .you, brier: avgUserBeforeBrier, runs: userBeforeRuns),
            Score(label: "You, after research", who: .you, brier: avgUserAfterBrier, runs: userAfterRuns),
        ]
    }
}

extension Format {
    static func brier(_ value: Double?) -> String {
        if let value, value > 0, value < 0.001 { "<0.001" } else { decimal(value, 3) }
    }

    /// Whole percents, except next to 0% and 100%.
    static func nearPercent(_ value: Double?) -> String {
        guard let value else { return "—" }
        if value > 0.99, value < 1 { return ">99%" }
        if value > 0, value < 0.01 { return "<1%" }
        return wholePercent(value)
    }
}

struct OutcomeRefresh: Decodable, Sendable {
    var marketsChecked: Int
    var newlyResolved: Int
    var stillOpen: Int
    var lookupFailures: Int

    var note: String {
        var parts = [
            "\(Format.count(marketsChecked, "market")) checked", "\(newlyResolved) newly resolved",
            "\(stillOpen) still open",
        ]
        if lookupFailures > 0 { parts.append(Format.count(lookupFailures, "lookup failure")) }
        return parts.joined(separator: " · ")
    }
}
