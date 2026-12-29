import Foundation

struct Scoreboard: Decodable, Sendable {
    struct Summary: Decodable, Sendable {
        var resolvedRuns: Int
        var resolvedMarkets: Int
        var pendingRuns: Int
        var unlinkedRuns: Int
        var scoredMarkets: Int
        var avgModelBrier: Double?
        var headToHeadMarkets: Int
        var headToHeadModelBrier: Double?
        var headToHeadMarketBrier: Double?
        var directionCalls: Int
        var directionHits: Int
        var tradeCount: Int
        var tradeWins: Int
        var totalPnl: Double
        var roiPerTrade: Double?
        var distinctMarkets: Int
        var publishedForecasts: Int
        var repeatedForecasts: Int
        var unknownForecasts: Int
        var userBeforeMarkets: Int
        var avgUserBeforeBrier: Double?
        var userAfterCalls: Int
        var userAfterHits: Int
        var blindMarkets: Int
        var avgBlindBrier: Double?
        var earlierBlindMarkets: Int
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
        var markets: Int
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
    /// With fewer markets than this, luck decides which side looks better.
    static let marketsToJudge = 30
    /// Smaller differences are a tie.
    static let tie = 0.01

    /// Who was more accurate, and the numbers behind it.
    var verdict: (title: String, note: String) {
        guard let model = headToHeadModelBrier, let market = headToHeadMarketBrier else {
            return ("Too early to tell", "No resolved market has both a forecast and a price yet.")
        }
        let scores = "Brier score: model \(Format.brier(model)), market \(Format.brier(market))."
        if headToHeadMarkets < Self.marketsToJudge {
            return ("Too early to tell", "\(headToHeadMarkets) of the \(Self.marketsToJudge) markets needed. \(scores)")
        }
        let title = abs(market - model) < Self.tie ? "Even so far" : market > model ? "Model ahead so far" : "Market ahead so far"
        return (title, "\(headToHeadMarkets) markets. \(scores)")
    }

    /// A percentage of a few calls looks more certain than it is.
    var hitRate: String {
        if directionCalls == 0 { return "—" }
        if directionCalls < Self.marketsToJudge { return "\(directionHits) of \(directionCalls)" }
        return Format.wholePercent(Double(directionHits) / Double(directionCalls))
    }

    /// A profit from a few trades gets no color, because it is mostly luck.
    var profitTone: Tone { tradeCount < Self.marketsToJudge ? .plain : totalPnl > 0 ? .good : totalPnl < 0 ? .bad : .plain }

    struct Score: Identifiable {
        enum Who { case model, market, you }
        var label: String
        var who: Who
        var brier: Double?
        var markets: Int
        var id: String { label }
    }

    var scores: [Score] {
        var rows = [
            Score(label: "Model, all forecasts", who: .model, brier: avgModelBrier, markets: scoredMarkets),
            Score(label: "Model, blind read", who: .model, brier: avgBlindBrier, markets: blindMarkets),
        ]
        if earlierBlindMarkets > 0 {
            rows.append(Score(label: "Model, earlier blind read", who: .model, brier: avgEarlierBlindBrier, markets: earlierBlindMarkets))
        }
        return rows + [
            Score(label: "Model, head-to-head", who: .model, brier: headToHeadModelBrier, markets: headToHeadMarkets),
            Score(label: "Market, head-to-head", who: .market, brier: headToHeadMarketBrier, markets: headToHeadMarkets),
            Score(label: "You, before research", who: .you, brier: avgUserBeforeBrier, markets: userBeforeMarkets),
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
