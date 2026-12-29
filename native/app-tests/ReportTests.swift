import Foundation
import Testing

@Suite struct ReportTests {
    @Test func comparesTheModelWithTheMarket() throws {
        let report = try Sample.report()
        #expect(report.recommendationHeadline == "Lean yes")
        #expect(abs(try #require(report.difference) - 0.078) < 1e-9)
        // The stored update wins over a subtraction.
        #expect(try Sample.report(run: ["evidence_update": 0.05]).difference == 0.05)
        #expect(try Sample.report(run: ["market_mid_prob": NSNull()]).difference == nil)
    }

    @Test func neverShowsAnInvalidForecast() throws {
        for report in [
            try Sample.report(request: ["quality_state": "invalid"]), try Sample.report(run: ["quality_state": "invalid"]),
        ] {
            #expect(report.forecast == nil)
            #expect(report.difference == nil)
            #expect(report.edgeSignal == nil)
            #expect(report.thesis.hasPrefix("Insufficient evidence"))
        }
        #expect(try Sample.report().forecast != nil)
    }

    @Test func checksTheEdgeCarefully() throws {
        let good = try #require(try Sample.report().edgeSignal)
        #expect(good.status == .favorable && good.side == .yes)
        #expect(good.conservativeProbability == 0.58 && good.livePrice == 0.55 && good.edgeAfterBuffer == 0.01)
        for change: [String: Any] in [
            ["confidence_label": "low"], ["priced_in_risk_label": "high"], ["p_low": 0.5], ["yes_exec_price": NSNull()],
            ["yes_exec_price": 1.0],
        ] {
            #expect(try Sample.report(run: change).edgeSignal?.status == .noEdge)
        }
        #expect(try Sample.report(request: ["status": "running"]).edgeSignal == nil)
        let no: [String: Any] = ["recommendation": ["recommendation_label": "lean_no", "edge_yes": -1, "edge_no": 0.1]]
        let against = try #require(try Sample.report(run: ["p_high": 0.3], no).edgeSignal)
        #expect(against.side == .no && against.livePrice == 0.47 && against.conservativeProbability == 0.7)
    }

    @Test func describesAnAnalysisWithoutAPrice() throws {
        let only: [String: Any] = ["recommendation": ["recommendation_label": "analysis_only"], "market": NSNull()]
        func read(_ run: [String: Any]) throws -> Report { try Sample.report(run: run, only) }
        #expect(try read([:]).recommendationHeadline == "Most likely: Yes")
        #expect(try read(["p_hat": 0.2]).recommendationHeadline == "Most likely: No")
        #expect(try read(["p_hat": 0.5]).recommendationHeadline == "Near coin flip")
        // Old runs have only words.
        #expect(try read(["p_hat": NSNull(), "qualitative_label": "leans_no"]).recommendationHeadline == "Most likely: No")
        let unknown = try read(["p_hat": NSNull(), "p_low": NSNull(), "qualitative_label": "insufficient_basis"])
        #expect(unknown.recommendationHeadline == "No directional read yet")
        #expect(unknown.recommendationNote?.hasPrefix("No linked Polymarket market") == true)
        #expect(unknown.estimateNote == "Qualitative read: insufficient basis.")
        #expect(try read(["p_hat": NSNull()]).estimateNote.contains("probability band"))
    }

    @Test func showsTheOriginalClaimOnlyWhenItDiffers() throws {
        #expect(try Sample.report().originalClaim == "Will Spain win?")
        #expect(try Sample.report(request: ["input_type": "market_id"]).originalClaim == nil)
        #expect(try Sample.report(run: ["market_match_json": ["original_claim": "Will Spain win the cup?"]]).originalClaim == nil)
    }

    @Test func followsARunningAnalysis() throws {
        let running: [String: Any] = ["status": "running"]
        var report = try Sample.report(request: running, run: nil)
        #expect(!report.briefIsReady)
        let quiet = try Sample.poll(request: running, ready: Sample.artifacts())
        #expect(!report.isMissingResults(of: quiet))
        report.apply(quiet)
        #expect(report.progress.percentComplete == 40 && report.updated == quiet.lastUpdatedAt)
        // A finished stage, and the end of the run, need the whole report.
        #expect(report.isMissingResults(of: try Sample.poll(request: running, ready: Sample.artifacts("rule_parse"))))
        #expect(report.isMissingResults(of: try Sample.poll(request: [:], ready: Sample.artifacts())))
        #expect(try Sample.report(request: ["status": "failed"], run: nil).briefIsReady)
    }

    @Test func neverShowsABareMarketNumber() throws {
        func title(_ input: String, _ text: String, _ status: String, _ market: String? = nil) throws -> String {
            let summary: AnalysisSummary = try Sample.read(Sample.request([
                "input_type": input, "input_text": text, "status": status, "market_title": market ?? NSNull(),
            ]))
            return summary.title
        }
        let address = "https://polymarket.com/event/rain"
        #expect(try title("market_id", "7745901", "queued", "Will it rain?") == "Will it rain?")
        #expect(try title("market_id", "7745901", "running") == "Loading the market…")
        #expect(try title("market_id", "7745901", "failed") == "Market 7745901")
        #expect(try title("market_url", address, "queued") == "Loading the market…")
        #expect(try title("market_url", address, "failed") == address)
        #expect(try title("custom_claim", "Will it rain?", "running") == "Will it rain?")
    }

    @Test func loadsTheMarketAsSoonAsItIsFound() throws {
        func progress(_ note: String?) -> [String: Any] {
            let stage: [String: Any] = ["key": "market_lookup", "label": "", "description": "", "status": "running", "note": note ?? NSNull()]
            return ["percent_complete": 0, "stages": [stage]]
        }
        let running: [String: Any] = ["status": "running", "input_type": "market_id"]
        func read(_ note: String?) throws -> Report {
            try Sample.report(request: running, run: nil, ["market": NSNull(), "progress": progress(note)])
        }
        #expect(try read(nil).marketNote == "The market appears here when it is found.")
        #expect(try read("Loading prices.").marketNote == "Loading prices.")
        #expect(try Sample.report(["market": NSNull()]).marketNote == "No linked market was used for this run.")

        let found = try Sample.poll(request: running.merging(["market_id": 3]) { $1 }, ready: Sample.artifacts())
        #expect(try read(nil).isMissingResults(of: found))
        #expect(try !read(nil).isMissingResults(of: Sample.poll(request: running, ready: Sample.artifacts())))
    }

    @Test func putsTheBestPassageFirst() throws {
        let source: [String: Any] = [
            "id": 1, "source_kind": "news", "source_tier": "reputable_news", "excerpt": "\n Skip to content\n\n \nSpain won.\n", "is_paywalled": false,
            "metadata_json": ["handle": "@@fifa "],
        ]
        func passage(_ id: Int, _ index: Int, _ score: Double) -> [String: Any] {
            ["id": id, "source_id": 1, "passage_index": index, "relevance_score": score, "text": ""]
        }
        let report = try Sample.report(run: [:], ["sources": [source], "passages": [passage(1, 2, 0.5), passage(2, 1, 0.5), passage(3, 9, 0.8)],
            "documents": [["source_id": 1, "extractor": "excerpt_fallback", "word_count": 110]]])
        #expect(report.passages(of: report.sources[0]).map(\.id) == [3, 2, 1])
        #expect(report.sources[0].handle == "fifa")
        #expect(report.reading(of: report.sources[0]) == "110 words read, excerpt fallback")
        #expect(report.sources[0].text == "Skip to content\nSpain won.")
    }

    @Test func separatesScoresFromReasons() {
        let long = splitEvidence("Model adjudication average: direction -0.47, relevance 0.56, reliability 0.94. The fact.\nMore.")
        #expect(long.scores == "Direction -0.47, relevance 0.56, reliability 0.94")
        #expect(long.text == "The fact.\nMore.")
        #expect(splitEvidence("Plain reason.").scores == nil)
    }

    @Test func readsTheJournal() throws {
        func event(_ type: String, _ payload: [String: Any]) throws -> JournalEvent {
            try Sample.read(["id": 1, "event_type": type, "payload_json": payload, "created_at": "2026-07-15T16:14:03Z"])
        }
        #expect(try event("before", ["prior_probability": 0.35, "intended_action": "no_bet"]).line == "Before · 35% Yes · No bet")
        #expect(try event("after", ["decision": "yes", "conviction": 4]).line == "After · Yes · 4/5")
    }

    @Test func acceptsOnlyARealChanceInTheJournal() {
        let typed = ["62.5", "62,5", " 0 ", "100", "", "101", "-1", "high", "nan"]
        #expect(typed.map { JournalDraft(estimate: $0).chance } == [0.625, 0.625, 0, 1, nil, nil, nil, nil, nil])
    }
}
