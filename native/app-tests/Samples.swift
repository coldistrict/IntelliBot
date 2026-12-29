import Foundation

/// Answers as the core sends them. Each test changes only what it is about.
enum Sample {
    static func read<Value: Decodable>(_ json: [String: Any]) throws -> Value {
        try JSONDecoder.engine.decode(Value.self, from: JSONSerialization.data(withJSONObject: json))
    }

    static func market(_ changes: [String: Any] = [:]) throws -> Market {
        try read(marketFields.merging(changes) { $1 })
    }

    static var marketFields: [String: Any] { [
        "polymarket_id": "example", "title": "Example market", "status": "active", "yes_bid": 0.14, "yes_ask": 0.145,
        "no_bid": 0.855, "no_ask": 0.86, "liquidity": 100_000, "volume_24h": 10_000, "change_24h": 0.045,
        "spread": 0.005, "yes_token_id": "token", "expiry_at": NSNull(), "cached_at": NSNull(),
        "research_edge_signal": ["status": "analysis_needed", "reason": "Research not run."],
    ] }

    static func request(_ changes: [String: Any] = [:]) -> [String: Any] {
        [
            "id": 7, "input_type": "custom_claim", "input_text": "Will Spain win?", "status": "complete",
            "updated_at": "2026-07-15T16:15:04.350403Z", "started_at": "2026-07-15T16:14:02Z",
            "completed_at": "2026-07-15T16:15:07Z", "template_selected": "official_event", "quality_state": "clean",
            "quality_reasons": [], "journal_event_count": 0, "estimated_cost_usd": 0.0137,
        ].merging(changes) { $1 }
    }

    static var run: [String: Any] { [
        "id": 57, "market_mid_prob": 0.54, "yes_exec_price": 0.55, "no_exec_price": 0.47, "p_hat": 0.618,
        "p_low": 0.58, "p_high": 0.66, "blind_p_hat": 0.67, "confidence_label": "medium", "priced_in_risk_label": "low",
        "recommendation_label": "lean_yes", "qualitative_label": "leans_yes", "quality_state": "clean",
        "market_match_json": ["original_claim": "Will Spain win?"], "final_summary": "A brief.",
        "created_at": "2026-07-15T16:14:03Z",
    ] }

    static func artifacts(_ ready: String...) -> [[String: Any]] {
        ["rule_parse", "retrieval", "social_intelligence", "factor_mapping", "brief_generation", "audit"].map {
            ["key": $0, "label": $0, "status": ready.contains($0) ? "complete" : "pending", "available": ready.contains($0)]
        }
    }

    static func progress(_ percent: Int) -> [String: Any] {
        ["percent_complete": percent, "current_label": "Retrieval", "stages": []]
    }

    static func report(
        request changes: [String: Any] = [:], run runChanges: [String: Any]? = [:], _ more: [String: Any] = [:]
    ) throws -> Report {
        let evidence: [[String: Any]] = []
        let fields: [String: Any] = [
            "request": request(changes), "progress": progress(100),
            "latest_run": runChanges.map { run.merging($0) { $1 } } ?? NSNull(),
            "recommendation": ["recommendation_label": "lean_yes", "edge_yes": 0.01, "edge_no": -0.2],
            "market": ["polymarket_id": "558934", "title": "Will Spain win the cup?"],
            "presentation": [
                "headline": "Will Spain win the cup?", "thesis": "Current read: YES 61.8%.",
                "brief_sections": [
                    "what_it_means": "Meaning.", "why_yes": evidence, "why_no": evidence, "context": evidence, "caveats": "Caveats.",
                ],
                "artifact_statuses": artifacts(),
            ] as [String: Any],
            "sources": [], "documents": [], "passages": [], "trusted_social_sources": [], "fact_claims": [], "reviews": [],
        ]
        return try read(fields.merging(more) { $1 })
    }

    static func poll(request changes: [String: Any], ready: [[String: Any]]) throws -> ReportProgress {
        try read([
            "request": request(changes), "progress": progress(40), "presentation": ["artifact_statuses": ready],
            "last_updated_at": "2026-07-15T16:14:30Z",
        ])
    }
}
