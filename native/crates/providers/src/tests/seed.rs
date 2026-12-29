//! Rows for tests.

use ib_core::enums::*;
use ib_core::rows::*;
use ib_core::{Session, py};
use serde_json::json;

pub fn market(s: &mut Session, polymarket_id: &str, outcome: Option<&str>) -> Market {
    let now = py::now();
    let mut market = Market {
        id: 0,
        polymarket_id: polymarket_id.into(),
        title: format!("Market {polymarket_id}"),
        url: Some(format!("https://polymarket.com/event/{polymarket_id}")),
        rules_text: Some("Sample rules".into()),
        description: None,
        yes_bid: Some(0.41),
        yes_ask: Some(0.43),
        no_bid: Some(0.57),
        no_ask: Some(0.59),
        liquidity: Some(25000.0),
        volume_24h: Some(5000.0),
        spread: Some(0.02),
        expiry_at: None,
        status: Some("active".into()),
        resolved_outcome: outcome.map(str::to_string),
        resolved_at: outcome.map(|_| now),
        yes_token_id: None,
        no_token_id: None,
        created_at: now,
        updated_at: now,
    };
    market.insert(s).unwrap();
    market
}

pub fn request(s: &mut Session, market_id: Option<i32>, status: RequestStatus) -> AnalysisRequest {
    let now = py::now();
    let mut request = AnalysisRequest {
        id: 0,
        mode: Mode::Manual,
        input_type: InputType::CustomClaim,
        input_text: "Will the event happen?".into(),
        input_payload: json!({}),
        progress_json: json!({}),
        market_id,
        template_requested: None,
        template_selected: None,
        status,
        current_stage: None,
        error_message: None,
        started_at: Some(now),
        completed_at: None,
        created_at: now,
        updated_at: now,
    };
    request.insert(s).unwrap();
    request
}

pub fn rule_parse(request_id: i32, question: &str) -> RuleParse {
    RuleParse {
        id: 0,
        analysis_request_id: request_id,
        market_id: None,
        question_text: question.into(),
        event: "The event happens".into(),
        entity_names: json!([]),
        action: "happen".into(),
        claim_family: ClaimFamily::OfficialEvent,
        yes_condition: "YES if it happens.".into(),
        no_condition: "NO otherwise.".into(),
        deadline_text: None,
        deadline_utc: None,
        timezone_text: None,
        resolution_definition: None,
        directional_scoring_policy: json!({}),
        official_resolution_source: None,
        fallback_sources: json!([]),
        official_domains: json!([]),
        ambiguity_flags: json!([]),
        clarity_score: 0.9,
        resolution_risk: 0.1,
        suitable_for_auto: true,
        deadline_provenance: json!({}),
        template_detected: TemplateKey::OfficialEvent,
        created_at: py::now(),
    }
}

/// A finished analysis with its published forecast. `adjust` changes both before they are saved.
pub fn forecast(
    s: &mut Session,
    market: Option<&Market>,
    adjust: impl FnOnce(&mut AnalysisRun, &mut PublishedForecast),
) -> AnalysisRun {
    let market_id = market.map(|market| market.id);
    let request = request(s, market_id, RequestStatus::Complete);
    let mut parse = rule_parse(request.id, "Will the event happen?");
    parse.insert(s).unwrap();
    let now = py::now();
    let mut run = AnalysisRun {
        id: 0,
        request_id: request.id,
        market_id,
        rule_parse_id: parse.id,
        template_selected: TemplateKey::OfficialEvent,
        market_mid_prob: None,
        yes_exec_price: None,
        no_exec_price: None,
        priced_in_risk_label: Some(PricedInRiskLabel::Low),
        numeric_estimate_available: true,
        numeric_estimate_reason: None,
        qualitative_label: None,
        p_hat: None,
        p_low: None,
        p_high: None,
        confidence_label: ConfidenceLabel::Medium,
        recommendation_label: RecommendationLabel::AnalysisOnly,
        why_wrong_summary: None,
        final_summary: None,
        quality_state: RunQuality::Clean,
        quality_reasons: json!([]),
        attempt_reason: AttemptReason::Original,
        market_match_json: json!({}),
        evidence_update: None,
        blind_p_hat: None,
        created_at: now,
    };
    let mut forecast = PublishedForecast {
        id: 0,
        analysis_run_id: 0,
        request_id: request.id,
        market_id,
        published_at: now,
        model_version: "test-model".into(),
        prompt_versions_json: json!({"blind_probability": ib_core::drafts::BLIND_PROMPT_VERSION}),
        market_snapshot_json: json!({}),
        quality_state: RunQuality::Clean,
        attempt_reason: AttemptReason::Original,
        is_repeat: false,
        p_hat: None,
        market_mid_prob: None,
        blind_p_hat: None,
    };
    adjust(&mut run, &mut forecast);
    run.insert(s).unwrap();
    forecast.analysis_run_id = run.id;
    forecast.insert(s).unwrap();
    run
}
