import Foundation
import Testing

@Suite struct MarketTests {
    private func check(_ changes: [String: Any] = [:]) throws -> HighChanceReturn {
        HighChanceReturn(try Sample.market(changes), ReturnSettings())
    }

    @Test func saysInHowManyDaysItEnds() throws {
        let now = Date(timeIntervalSince1970: 0)
        #expect(try Sample.market(["expiry_at": "1970-01-10T12:00:00Z"]).ending(from: now) == "Ends in 9 days")
        #expect(try Sample.market(["expiry_at": "1970-01-02T00:00:00Z"]).ending(from: now) == "Ends in 1 day")
        #expect(try Sample.market().ending(from: now) == nil)
    }

    @Test func findsTheLikelierSide() throws {
        let result = try check()
        #expect(result.qualifies && result.side == .no && result.price == 0.86 && result.maximumLoss == 100)
        #expect(abs(result.chance! - 0.8575) < 1e-9)
        #expect(abs(result.profit! - 15.279) < 0.001)
    }

    @Test func refusesWeakReturns() throws {
        let coin = try check(["yes_bid": 0.5, "yes_ask": 0.5025, "no_bid": 0.4975, "no_ask": 0.5])
        #expect(!coin.qualifies && coin.reason == "No side reaches 60% market-implied probability.")
        let small = try check(["yes_bid": 0.004, "yes_ask": 0.005, "no_bid": 0.995, "no_ask": 0.996])
        #expect(!small.qualifies && small.reason.contains("estimated profit does not reach $1.00"))
        let wide = try check(["yes_bid": 0.1, "yes_ask": 0.2, "no_bid": 0.8, "no_ask": 0.9])
        #expect(!wide.qualifies && wide.reason.contains("wider than the 5% execution guardrail"))
    }

    @Test func keepsTheSpreadLimitExact() throws {
        let exact: [String: Any] = ["yes_bid": 0.7, "yes_ask": 0.75, "no_bid": 0.25, "no_ask": 0.3]
        #expect(try check(exact).qualifies)
        for wrong: [String: Any] in [["yes_bid": NSNull()], ["yes_bid": 0.8], ["expiry_at": "2001-01-01T00:00:00Z"]] {
            #expect(try !check(exact.merging(wrong) { $1 }).qualifies)
        }
    }

    @Test func featuresOneMovingMarketPerEvent() throws {
        let items = try [
            Sample.market(["polymarket_id": "settled", "event_slug": "a", "yes_bid": 0.99, "yes_ask": 1]),
            Sample.market(["polymarket_id": "unpriced", "yes_bid": NSNull()]),
            Sample.market(["polymarket_id": "first", "event_slug": "b"]),
            Sample.market(["polymarket_id": "second", "event_slug": "b"]),
            Sample.market(["polymarket_id": "wide", "event_slug": "c", "spread": 0.2]),
        ]
        #expect(featured(items).map(\.id) == ["first", "settled", "wide", "unpriced"])
        #expect(featured(items, count: 1).map(\.id) == ["first"])
    }

    @Test func readsAMarket() throws {
        let market = try Sample.market(["description": "Rules.", "rules_text": "Rules."])
        #expect(market.volume24H == 10_000 && market.change24H == 0.045)
        #expect(market.isOpen && !market.isAnalyzed && market.rules == ["Rules."])
        #expect(try !Sample.market(["cached_at": "2026-07-15T16:14:03Z"]).isOpen)
        #expect(try !Sample.market(["expiry_at": "2001-01-01T00:00:00Z"]).isOpen)
    }

    @Test func scalesTheChart() {
        #expect(priceScale([0.405, 0.541]).range == 0.4...0.6)
        #expect(priceScale([0.999, 1]).range.upperBound == 1)
        #expect(priceScale([0, 0.001]).range.lowerBound == 0)
        #expect(priceScale([0.5]).step == 0.001)
    }

    @Test func loadsPicturesOnlyFromPolymarket() {
        #expect(marketImage("https://polymarket-upload.s3.us-east-2.amazonaws.com/cup.png") != nil)
        #expect(marketImage("https://img.polymarket.com/cup.png") != nil)
        for address in ["https://example.com/cup.png", "http://img.polymarket.com/a", "https://example.com/?https://img.polymarket.com/a", nil] {
            #expect(marketImage(address) == nil)
        }
    }

    @Test func opensOnlyWebAddresses() {
        #expect(webAddress("https://polymarket.com/event/a") != nil)
        #expect(webAddress("HTTP://example.com") != nil)
        for address in ["file:///etc/passwd", "javascript:alert(1)", "https://", "", nil] { #expect(webAddress(address) == nil) }
    }
}
