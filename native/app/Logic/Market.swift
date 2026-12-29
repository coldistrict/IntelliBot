import Foundation

enum Side: String, Decodable, Sendable {
    case yes, no
    var title: String { rawValue.capitalized }
}

/// Whether earlier research found a price worth looking at.
struct EdgeSignal: Decodable, Sendable, Hashable {
    enum Status: String, Decodable {
        case favorable, noEdge = "no_favorable_setup", needsAnalysis = "analysis_needed"
        var title: String {
            switch self {
            case .favorable: "Research edge"
            case .noEdge: "No research edge"
            case .needsAnalysis: "Unanalyzed"
            }
        }
    }
    var status: Status
    var side: Side?
    var conservativeProbability: Double?
    var livePrice: Double?
    var edgeAfterBuffer: Double?
    var confidence: String?
    var analysisId: Int?
    var analyzedAt: Date?
    var reason: String
}

/// A live Polymarket market.
struct Market: Decodable, Identifiable, Sendable, Hashable {
    var polymarketId: String
    var title: String
    var url: String?
    var rulesText: String?
    var description: String?
    var yesBid: Double?
    var yesAsk: Double?
    var noBid: Double?
    var noAsk: Double?
    var liquidity: Double?
    var volume24H: Double?
    var spread: Double?
    var expiryAt: Date?
    var status: String?
    var category: String?
    var eventSlug: String?
    var image: String?
    var yesTokenId: String?
    var change24H: Double?
    var cachedAt: Date?
    var researchEdgeSignal: EdgeSignal

    var id: String { polymarketId }
    var yes: Double? { midpoint(yesBid, yesAsk) }
    var no: Double? { midpoint(noBid, noAsk) }
    var isActive: Bool { status == "active" }
    var isEnded: Bool { expiryAt.map { $0 <= .now } ?? false }
    var isAnalyzed: Bool { researchEdgeSignal.status != .needsAnalysis }
    /// Live prices, and still trading.
    var isOpen: Bool { cachedAt == nil && isActive && !isEnded }
    /// `Ends in 9 days`.
    func ending(from now: Date = .now) -> String? {
        expiryAt.map { "Ends in \(Format.count(max(0, Int($0.timeIntervalSince(now) / 86_400)), "day"))" }
    }
    var bookmark: Bookmark { Bookmark(polymarketId: polymarketId, title: title, image: image) }

    /// The rules, without repeating a text that Polymarket sends twice.
    var rules: [String] {
        let main = description ?? rulesText ?? ""
        return [main, rulesText == main ? "" : rulesText ?? ""].filter { !$0.isEmpty }
    }

    private func midpoint(_ bid: Double?, _ ask: Double?) -> Double? {
        if let bid, let ask { (bid + ask) / 2 } else { nil }
    }
}

struct MarketList: Decodable, Sendable {
    var items: [Market]
    var nextCursor: String?
}

struct Bookmark: Codable, Identifiable, Hashable, Sendable {
    var polymarketId: String
    var title: String
    var image: String?
    var id: String { polymarketId }
}

/// Only pictures from Polymarket itself are loaded.
func marketImage(_ address: String?) -> URL? {
    let known = /https:\/\/(polymarket-upload\.s3(\.us-east-2)?\.amazonaws\.com|[\w-]+\.polymarket\.com)\/.*/
    return address.flatMap { $0.wholeMatch(of: known) == nil ? nil : URL(string: $0) }
}

/// One market per event for the overview. Markets that still move come first, so the
/// overview is not full of outcomes that are nearly settled.
func featured(_ items: [Market], count: Int = 5) -> [Market] {
    let priced = items.filter { $0.yes != nil }
    let moving = priced.filter { (0.03...0.97).contains($0.yes!) && $0.yesTokenId != nil && ($0.spread ?? 1) <= 0.1 }
    var events = Set<String>()
    return Array((moving + priced + items).filter { market in
        let slug = market.eventSlug ?? ""
        return events.insert(slug.isEmpty ? market.polymarketId : slug).inserted
    }.prefix(count))
}

struct PricePoint: Decodable, Sendable, Equatable {
    var observedAt: Date
    var price: Double
}

enum PriceRange: String, CaseIterable, Identifiable {
    case day = "1d", week = "1w", month = "1m", all = "max"
    var id: Self { self }
    var title: String { self == .all ? "All" : rawValue.uppercased() }
    var spokenTitle: String {
        switch self {
        case .day: "1 day"
        case .week: "1 week"
        case .month: "1 month"
        case .all: "All time"
        }
    }
}

/// The part of 0–100% that the chart shows: a few round steps around the prices.
func priceScale(_ prices: [Double]) -> (range: ClosedRange<Double>, step: Double) {
    let low = (prices.min() ?? 0) * 100, high = (prices.max() ?? 1) * 100
    let step = [0.1, 0.25, 0.5, 1, 2, 2.5, 5, 10, 15, 20, 25].first {
        (high / $0).rounded(.up) - (low / $0).rounded(.down) <= 4
    } ?? 25
    let bottom = max(0, min(100 - 4 * step, (low / step).rounded(.down) * step))
    return (bottom / 100...(bottom + 4 * step) / 100, step / 100)
}

struct MarketCandidate: Decodable, Identifiable, Sendable, Hashable {
    var marketId: String
    var title: String
    var score: Double
    var confidence: String
    var id: String { marketId }
}

struct MarketCandidates: Decodable, Sendable, Equatable {
    var candidates: [MarketCandidate]
    var autoLink: Bool
}
