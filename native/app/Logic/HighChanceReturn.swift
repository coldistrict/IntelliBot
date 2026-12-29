import Foundation

struct ReturnSettings: Codable, Equatable {
    var stake = 100.0
    var minimumChance = 0.6
    var minimumProfit = 1.0
}

/// What the likelier side of a market would pay. It uses market prices only, not research.
struct HighChanceReturn: Equatable {
    static let allowance = 0.01
    static let widestSpread = 0.05

    var qualifies = false
    var side: Side?
    var chance: Double?
    var price: Double?
    /// After the execution allowance.
    var profit: Double?
    var maximumLoss: Double
    var reason: String

    init(_ market: Market, _ settings: ReturnSettings) {
        let stake = max(settings.stake, 0)
        maximumLoss = stake
        let sides: [(side: Side, bid: Double, ask: Double, chance: Double)] = [
            (Side.yes, market.yesBid, market.yesAsk, market.yes), (.no, market.noBid, market.noAsk, market.no),
        ].compactMap { side, bid, ask, chance in
            guard let bid, let ask, let chance, bid > 0, bid <= ask, ask < 1 else { return nil }
            return (side, bid, ask, chance)
        }
        guard let best = sides.max(by: { $0.chance < $1.chance }) else {
            reason = "Executable bid and ask prices are unavailable."
            return
        }
        let profit = stake * (1 / best.ask - 1) - stake * Self.allowance
        (side, chance, price, self.profit) = (best.side, best.chance, best.ask, profit)
        // Prices are decimals, so their difference needs rounding before it meets a limit.
        let spread = ((best.ask - best.bid) * 1e8).rounded() / 1e8

        if !market.isActive || market.isEnded {
            reason = "The market is not active."
        } else if best.chance < settings.minimumChance {
            reason = "No side reaches \(Format.percent(settings.minimumChance)) market-implied probability."
        } else if profit < settings.minimumProfit {
            reason = "The estimated profit does not reach \(Format.money(settings.minimumProfit)) after the 1% execution allowance."
        } else if spread > Self.widestSpread {
            reason = "The bid-ask spread is wider than the 5% execution guardrail."
        } else {
            reason = "\(best.side.title) clears your chance and buffered-profit settings."
            qualifies = true
        }
    }
}
