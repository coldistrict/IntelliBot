import Foundation
import Testing

@Suite struct FormatTests {
    @Test func percents() {
        #expect([0.618, 0.54, 0.6855, 0.0004, 0.9995, 0, 1].map(Format.percent) == ["61.8%", "54%", "68.5%", "<0.1%", ">99.9%", "0%", "100%"])
        #expect(Format.percent(nil) == "—")
        #expect(["no source found", "Done.", ""].map(Format.fullSentence) == ["No source found.", "Done.", ""])
        #expect([0.995, 0.004, 0.5].map(Format.nearPercent) == [">99%", "<1%", "50%"])
    }

    @Test func signs() {
        #expect(Format.points(0.078) == "+7.8 pts" && Format.points(-0.031) == "−3.1 pts" && Format.points(0) == "0.0 pts")
        #expect(Format.change(0.045) == "+4.5 pp" && Format.change(-0.00001) == "−<0.1 pp" && Format.change(0) == "0 pp")
        #expect(Format.weight(0.2) == "+0.2000" && Format.weight(-0.05) == "−0.0500")
        #expect(Format.signedMoney(-12.5) == "−$12.50" && Format.signedMoney(3) == "+$3.00" && Format.signedMoney(0) == "$0.00")
    }

    @Test func amounts() {
        #expect([324_500, 86_200, 8_136_588, 999_999, 12, 1_200_000_000].map(Format.shortMoney) == ["$324.5K", "$86.2K", "$8.1M", "$1M", "$12", "$1.2B"])
        #expect(Format.duration(65) == "1m 5s" && Format.duration(-3) == "0s")
        #expect(Format.brier(0.0004) == "<0.001" && Format.brier(0.25) == "0.250" && Format.brier(nil) == "—")
        #expect(Format.sentence("lean_yes") == "Lean yes" && Format.count(1, "run") == "1 run" && Format.count(1200, "run") == "1,200 runs")
    }
}

@Suite struct DraftTests {
    private func found(_ auto: Bool, _ ids: String...) throws -> MarketCandidates {
        try Sample.read(["auto_link": auto, "candidates": ids.map { ["market_id": $0, "title": $0, "score": 0.9, "confidence": "high"] }])
    }

    @Test func keepsTheChoiceOfXWhenTheTemplateChanges() {
        var draft = AnalysisDraft()
        #expect(draft.usesLiveX)
        draft.template = .officialEvent
        #expect(!draft.usesLiveX)
        draft.usesLiveX = true
        draft.template = .general
        draft.template = .officialEvent
        #expect(draft.usesLiveX)
    }

    @Test func keepsOneTextPerKind() {
        var draft = AnalysisDraft()
        draft.text = "Will it rain?"
        draft.kind = .marketID
        #expect(draft.text.isEmpty)
        draft.text = "12a"
        #expect(!draft.isValid)
        draft.text = " 12 "
        #expect(draft.isValid && draft.parameters["polymarket_market_id"] == .text("12"))
        draft.kind = .address
        draft.text = "https://example.com/event/a"
        #expect(!draft.isValid)
        draft.text = "https://www.polymarket.com/event/a"
        #expect(draft.isValid)
        draft.kind = .claim
        #expect(draft.text == "Will it rain?")
        draft.text = String(repeating: "a", count: 600)
        #expect(draft.text.count == 500)
    }

    @Test func confirmsAMatchOnlyForItsClaim() throws {
        var draft = AnalysisDraft()
        draft.text = "Will Spain win?"
        draft.show(try found(true, "1", "2"), for: "Will Spain win?")
        #expect(draft.parameters["confirmed_polymarket_market_id"] == .text("1"))
        #expect(draft.parameters["skip_market_lookup"] == nil)
        draft.text = "Will France win?"
        #expect(draft.selected == nil && draft.matches == nil)
        // A slow answer for the earlier claim changes nothing.
        draft.show(try found(true, "1"), for: "Will Spain win?")
        #expect(draft.matches == nil)
    }

    @Test func leavingEveryMatchUnselectedMeansNoMarket() throws {
        var draft = AnalysisDraft()
        draft.text = "Will Spain win?"
        draft.show(try found(false, "1"), for: draft.value)
        #expect(draft.selected == nil && draft.parameters["skip_market_lookup"] == .flag(true))
        draft.show(try found(false), for: draft.value)
        #expect(draft.parameters["skip_market_lookup"] == nil)
        draft.linksMarket = false
        #expect(draft.matches == nil && draft.parameters["skip_market_lookup"] == .flag(true))
        draft.kind = .marketID
        #expect(draft.parameters["skip_market_lookup"] == nil)
    }
}

@Suite struct ScoreboardTests {
    private func summary(_ changes: [String: Any]) throws -> Scoreboard.Summary {
        var fields: [String: Any] = ["total_pnl": 0]
        for name in [
            "resolved_runs", "resolved_markets", "pending_runs", "unlinked_runs", "scored_markets", "head_to_head_markets",
            "direction_calls", "direction_hits", "trade_count", "trade_wins", "distinct_markets", "published_forecasts",
            "repeated_forecasts", "unknown_forecasts", "user_before_markets", "user_after_calls", "user_after_hits",
            "blind_markets", "earlier_blind_markets",
        ] { fields[name] = 0 }
        return try Sample.read(fields.merging(changes) { $1 })
    }

    @Test func judgesOnlyWithEnoughMarkets() throws {
        func verdict(_ markets: Int, _ model: Double, _ market: Double) throws -> (title: String, note: String) {
            try summary(["head_to_head_markets": markets, "head_to_head_model_brier": model, "head_to_head_market_brier": market]).verdict
        }
        #expect(try summary([:]).verdict.title == "Too early to tell")
        #expect(try verdict(29, 0.1, 0.3) == ("Too early to tell", "29 of the 30 markets needed. Brier score: model 0.100, market 0.300."))
        #expect(try verdict(30, 0.1, 0.3).title == "Model ahead so far")
        #expect(try verdict(30, 0.3, 0.1).title == "Market ahead so far")
        #expect(try verdict(30, 0.2, 0.205).title == "Even so far")
    }

    @Test func showsAFewCallsAsACount() throws {
        #expect(try summary([:]).hitRate == "—")
        #expect(try summary(["direction_calls": 4, "direction_hits": 3]).hitRate == "3 of 4")
        #expect(try summary(["direction_calls": 40, "direction_hits": 30]).hitRate == "75%")
        #expect(try summary(["trade_count": 2, "total_pnl": 150]).profitTone == .plain)
        #expect(try summary(["trade_count": 30, "total_pnl": -150]).profitTone == .bad)
    }

    @Test func showsEarlierBlindReadsOnlyWhenTheyExist() throws {
        #expect(try summary([:]).scores.count == 5)
        #expect(try summary(["earlier_blind_markets": 2, "avg_earlier_blind_brier": 0.2]).scores[2].markets == 2)
    }

    @Test func describesACheck() throws {
        func note(_ failures: Int) throws -> String {
            let check: OutcomeRefresh = try Sample.read(["markets_checked": 1, "newly_resolved": 0, "still_open": 1, "lookup_failures": failures])
            return check.note
        }
        #expect(try note(0) == "1 market checked · 0 newly resolved · 1 still open")
        #expect(try note(2).hasSuffix("2 lookup failures"))
    }
}

@Suite struct ProviderTests {
    private func item(_ provider: String, _ status: String, _ type: String) throws -> Billing.Item {
        try Sample.read([
            "provider": provider, "status": status, "balance_type": type, "remaining_usd": 40, "spent_month_usd": 10,
            "credit_balance_usd": 25.5, "message": "", "setup_fields": [], "dashboard_url": "",
        ])
    }

    /// The same fields are in the test of the answer in `crates/providers/src/tests/api.rs`.
    @Test func showsWhichServicesHaveAKey() throws {
        let status: ProviderStatus = try Sample.read([
            "openai_configured": true, "grok_configured": true, "search_configured": true, "fred_configured": false,
        ])
        #expect(status.rows.map(\.name) == ["OpenAI", "Grok", "Tavily", "FRED"])
        #expect(status.rows.map(\.isConfigured) == [true, true, true, false])
    }

    @Test func tellsAnEstimateFromABalance() throws {
        #expect(try item("openai", "available", "estimated").headline == ("Estimated remaining", "$40.00"))
        #expect(try item("openai", "available", "usage_only").headline == ("Spent this month", "$10.00"))
        #expect(try item("grok", "available", "exact").headline == ("Prepaid credits left", "$25.50"))
        #expect(try item("grok", "setup_required", "unavailable").headline.value == "Not connected")
        #expect(try item("grok", "available", "exact").badge.text == "Exact balance")
        #expect(try item("grok", "error", "unavailable").badge.text == "Needs attention")
    }
}

@Suite struct BackupTests {
    @Test func saysWhenTheLastCopyWasMade() throws {
        let backup: Backup = try Sample.read([
            "main": ["folder": "/tmp/a", "copies": 2, "last_at": "2026-12-29T11:08:12Z", "last_analyses": 58],
            "second": ["folder": "/tmp/b", "copies": 0, "last_at": NSNull(), "last_analyses": NSNull()], "problem": NSNull(),
        ])
        #expect(backup.main.last.contains("Dec 29, 2026") && backup.main.last.hasSuffix("58 analyses"))
        #expect(backup.second?.last == "None yet" && backup.problem == nil)
    }
}
