//! One struct per database table, with the columns in table order.

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::enums::*;
use crate::values::table;

table!(AnalysisRequest, "analysis_requests", {
    mode: Mode,
    input_type: InputType,
    input_text: String,
    input_payload: Value,
    progress_json: Value,
    market_id: Option<i32>,
    template_requested: Option<TemplateKey>,
    template_selected: Option<TemplateKey>,
    status: RequestStatus,
    current_stage: Option<String>,
    error_message: Option<String>,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
});

table!(AnalysisRun, "analysis_runs", {
    request_id: i32,
    market_id: Option<i32>,
    rule_parse_id: i32,
    template_selected: TemplateKey,
    market_mid_prob: Option<f64>,
    yes_exec_price: Option<f64>,
    no_exec_price: Option<f64>,
    priced_in_risk_label: Option<PricedInRiskLabel>,
    numeric_estimate_available: bool,
    numeric_estimate_reason: Option<String>,
    qualitative_label: Option<QualitativeLabel>,
    p_hat: Option<f64>,
    p_low: Option<f64>,
    p_high: Option<f64>,
    confidence_label: ConfidenceLabel,
    recommendation_label: RecommendationLabel,
    why_wrong_summary: Option<String>,
    final_summary: Option<String>,
    quality_state: RunQuality,
    quality_reasons: Value,
    attempt_reason: AttemptReason,
    market_match_json: Value,
    evidence_update: Option<f64>,
    blind_p_hat: Option<f64>,
    created_at: DateTime<Utc>,
});

table!(Document, "documents", {
    analysis_run_id: i32,
    source_id: i32,
    canonical_url: Option<String>,
    title: Option<String>,
    domain: Option<String>,
    extractor: Option<String>,
    content_text: String,
    content_hash: String,
    word_count: i32,
    fetched_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
});

table!(ExecutionEvent, "execution_events", {
    request_id: i32,
    analysis_run_id: Option<i32>,
    stage_key: String,
    event_kind: String,
    provider: Option<String>,
    model: Option<String>,
    task_name: Option<String>,
    prompt_version: Option<String>,
    result_mode: ExecutionResultMode,
    cache_hit: bool,
    attempt_count: i32,
    latency_ms: i32,
    prompt_tokens: i32,
    completion_tokens: i32,
    estimated_cost_usd: f64,
    error_class: Option<String>,
    detail_json: Value,
    created_at: DateTime<Utc>,
});

table!(FactClaim, "fact_claims", {
    analysis_run_id: i32,
    source_id: i32,
    passage_id: Option<i32>,
    normalized_fact: String,
    exact_quote: String,
    claim_type: ClaimType,
    directness: Directness,
    event_date: Option<DateTime<Utc>>,
    extracted_timestamp: Option<DateTime<Utc>>,
    verifier_status: VerifierStatus,
    verifier_notes: Option<String>,
    evidence_role: EvidenceRole,
    uniqueness_group: Option<String>,
    created_at: DateTime<Utc>,
});

table!(Factor, "factors", {
    analysis_run_id: i32,
    fact_claim_id: i32,
    stance: Stance,
    strength: Strength,
    evidence_role: EvidenceRole,
    used_in_scoring: bool,
    exclusion_reason: Option<String>,
    source_weight: f64,
    freshness_multiplier: f64,
    uniqueness_multiplier: f64,
    template_multiplier: f64,
    final_weight: f64,
    rationale: Option<String>,
    created_at: DateTime<Utc>,
});

table!(JournalEvent, "journal_events", {
    analysis_run_id: i32,
    event_type: JournalEventType,
    payload_json: Value,
    created_at: DateTime<Utc>,
});

table!(Market, "markets", {
    polymarket_id: String,
    title: String,
    url: Option<String>,
    rules_text: Option<String>,
    description: Option<String>,
    yes_bid: Option<f64>,
    yes_ask: Option<f64>,
    no_bid: Option<f64>,
    no_ask: Option<f64>,
    liquidity: Option<f64>,
    volume_24h: Option<f64>,
    spread: Option<f64>,
    expiry_at: Option<DateTime<Utc>>,
    status: Option<String>,
    resolved_outcome: Option<String>,
    resolved_at: Option<DateTime<Utc>>,
    yes_token_id: Option<String>,
    no_token_id: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
});

table!(MarketPricePoint, "market_price_points", {
    market_id: i32,
    token_id: String,
    outcome: String,
    price: f64,
    observed_at: DateTime<Utc>,
    fetched_at: DateTime<Utc>,
});

table!(ModelResponseCache, "model_response_caches", {
    provider: String,
    model: String,
    task_name: String,
    prompt_version: String,
    input_hash: String,
    output_json: Value,
    created_at: DateTime<Utc>,
});

table!(Passage, "passages", {
    analysis_run_id: i32,
    source_id: i32,
    document_id: i32,
    passage_index: i32,
    relevance_score: f64,
    text: String,
    created_at: DateTime<Utc>,
});

table!(PublishedForecast, "published_forecasts", {
    analysis_run_id: i32,
    request_id: i32,
    market_id: Option<i32>,
    published_at: DateTime<Utc>,
    model_version: String,
    prompt_versions_json: Value,
    market_snapshot_json: Value,
    quality_state: RunQuality,
    attempt_reason: AttemptReason,
    is_repeat: bool,
    p_hat: Option<f64>,
    market_mid_prob: Option<f64>,
    blind_p_hat: Option<f64>,
});

table!(Recommendation, "recommendations", {
    analysis_run_id: i32,
    recommendation_label: RecommendationLabel,
    confidence_label: ConfidenceLabel,
    edge_yes: Option<f64>,
    edge_no: Option<f64>,
    rationale_json: Value,
    created_at: DateTime<Utc>,
});

table!(Review, "reviews", {
    analysis_run_id: i32,
    decision: ReviewDecision,
    note: Option<String>,
    created_at: DateTime<Utc>,
});

table!(RuleParse, "rule_parses", {
    analysis_request_id: i32,
    market_id: Option<i32>,
    question_text: String,
    event: String,
    entity_names: Value,
    action: String,
    claim_family: ClaimFamily,
    yes_condition: String,
    no_condition: String,
    deadline_text: Option<String>,
    deadline_utc: Option<DateTime<Utc>>,
    timezone_text: Option<String>,
    resolution_definition: Option<String>,
    directional_scoring_policy: Value,
    official_resolution_source: Option<String>,
    fallback_sources: Value,
    official_domains: Value,
    ambiguity_flags: Value,
    clarity_score: f64,
    resolution_risk: f64,
    suitable_for_auto: bool,
    deadline_provenance: Value,
    template_detected: TemplateKey,
    created_at: DateTime<Utc>,
});

table!(Snapshot, "snapshots", {
    market_id: i32,
    analysis_run_id: Option<i32>,
    snapshot_type: SnapshotType,
    yes_bid: Option<f64>,
    yes_ask: Option<f64>,
    no_bid: Option<f64>,
    no_ask: Option<f64>,
    midpoint_yes: Option<f64>,
    outcome: Option<String>,
    created_at: DateTime<Utc>,
});

table!(SocialIntelSummary, "social_intel_summaries", {
    analysis_run_id: i32,
    consensus_label: ConsensusLabel,
    consensus_strength: ConsensusStrength,
    narrative_phase: NarrativePhase,
    summary: String,
    key_themes: Value,
    trusted_accounts_count: i32,
    broad_posts_sampled: i32,
    created_at: DateTime<Utc>,
});

table!(Source, "sources", {
    analysis_run_id: i32,
    url: Option<String>,
    domain: Option<String>,
    title: Option<String>,
    source_kind: SourceKind,
    source_tier: SourceTier,
    published_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
    content_hash: String,
    excerpt: String,
    canonical_url: Option<String>,
    is_paywalled: bool,
    metadata_json: Value,
    lane: String,
    exclusion_reason: Option<String>,
    created_at: DateTime<Utc>,
});
