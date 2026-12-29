//! Works out what exactly the question asks, and opens the analysis run.

use chrono::{DateTime, Utc};
use ib_core::drafts::RuleParseDraft;
use ib_core::enums::*;
use ib_core::ledger;
use ib_core::ports::{MarketRecord, ModelCall};
use ib_core::rows::{AnalysisRequest, AnalysisRun, Market, RuleParse};
use ib_core::{Error, Result, matching, progress, py};
use serde_json::{Value, json};

use crate::Run;
use crate::market::{is_set, prior};
use crate::questions::{
    conditions, detect_action, detect_template, entity_names, looks_binary, news_subject, official_domains,
    scoring_policy,
};

const MAX_QUERY_CHARS: usize = 200;

impl Run<'_> {
    /// The rules, and the words to search the web with.
    pub fn parse_rules(
        &self,
        request: &mut AnalysisRequest,
        market: Option<&Market>,
        opened: Option<DateTime<Utc>>,
    ) -> Result<(RuleParse, String)> {
        progress::running(request, "rule_parse", "Interpreting the rules, deadline, and resolution logic.");
        self.save(request)?;

        let mut context = vec![
            format!("today_utc: {}", py::now().date_naive()),
            format!("request_mode: {}", request.mode),
            format!("input_type: {}", request.input_type),
            format!("input_text: {}", request.input_text),
        ];
        if let Some(template) = request.template_requested {
            context.push(format!("template_requested: {template}"));
        }
        let deadline = &request.input_payload["deadline_text"];
        if is_set(deadline) {
            context.push(format!("deadline_text: {}", deadline.as_str().unwrap_or_default()));
        }
        let expiry = market.and_then(|market| market.expiry_at).map(py::isoformat);
        let opened = opened.map(py::isoformat);
        if let Some(market) = market {
            context.push(format!("market_title: {}", market.title));
            context.push(format!("market_rules: {}", market.rules_text.as_deref().unwrap_or_default()));
            context
                .push(format!("market_description: {}", market.description.as_deref().unwrap_or_default()));
            context.push(format!("market_opened: {}", opened.as_deref().unwrap_or("unknown")));
            context.push(format!("market_expiry: {}", expiry.as_deref().unwrap_or_default()));
        }
        let prompt = crate::fill(include_str!("../prompts/rule_parse_v3.txt"), &context);
        let call = ModelCall::new::<RuleParseDraft>(
            "rule_parse",
            "rule_parse_v3",
            "Return conservative structured JSON only.",
            &prompt,
        );
        let openai = &*self.processor.openai;
        let draft = self.ask(openai, &call, true)?.unwrap_or_else(|| fallback_rules(request, market));

        let source = if openai.is_configured() { "model_parse" } else { "deterministic_fallback" };
        let note = format!(
            "Detected the {} template with clarity {:.2}.",
            draft.template_detected, draft.clarity_score
        );
        let query = match py::strip(&draft.search_query) {
            "" => news_subject(&draft.question_text),
            query => py::first(query, MAX_QUERY_CHARS).to_string(),
        };
        let mut rules = RuleParse {
            id: 0,
            analysis_request_id: request.id,
            market_id: market.map(|market| market.id),
            question_text: draft.question_text,
            event: draft.event,
            entity_names: draft.entity_names.into(),
            action: draft.action,
            claim_family: draft.claim_family,
            yes_condition: draft.yes_condition,
            no_condition: draft.no_condition,
            deadline_text: draft.deadline_text,
            deadline_utc: draft.deadline_utc,
            timezone_text: draft.timezone_text,
            resolution_definition: draft.resolution_definition,
            directional_scoring_policy: serde_json::to_value(draft.directional_scoring_policy)
                .map_err(|error| Error::Internal(error.to_string()))?,
            official_resolution_source: draft.official_resolution_source,
            fallback_sources: draft.fallback_sources.into(),
            official_domains: draft.official_domains.into(),
            ambiguity_flags: draft.ambiguity_flags.into(),
            clarity_score: draft.clarity_score,
            resolution_risk: draft.resolution_risk,
            suitable_for_auto: draft.suitable_for_auto,
            deadline_provenance: json!({
                "source": source,
                "input_deadline": deadline,
                "market_opened": opened,
                "market_expiry": expiry,
                "starts_utc": draft.starts_utc.map(py::isoformat),
            }),
            template_detected: draft.template_detected,
            created_at: py::now(),
        };
        progress::complete(request, "rule_parse", &note);
        self.db.with(|s| rules.insert(s))?;
        self.save(request)?;
        Ok((rules, query))
    }

    pub fn create_analysis(
        &self,
        request: &AnalysisRequest,
        market: Option<&Market>,
        rules: &RuleParse,
    ) -> Result<AnalysisRun> {
        let has_prices = market.is_some_and(|market| market.yes_ask.is_some() && market.no_ask.is_some());
        let mut analysis = AnalysisRun {
            id: 0,
            request_id: request.id,
            market_id: market.map(|market| market.id),
            rule_parse_id: rules.id,
            template_selected: rules.template_detected,
            market_mid_prob: prior(market),
            yes_exec_price: market.and_then(|market| market.yes_ask),
            no_exec_price: market.and_then(|market| market.no_ask),
            priced_in_risk_label: Some(PricedInRiskLabel::Medium),
            numeric_estimate_available: false,
            numeric_estimate_reason: Some("Scoring has not finished yet.".into()),
            qualitative_label: None,
            p_hat: None,
            p_low: None,
            p_high: None,
            confidence_label: ConfidenceLabel::Low,
            recommendation_label: if has_prices {
                RecommendationLabel::NeedsMoreResearch
            } else {
                RecommendationLabel::AnalysisOnly
            },
            why_wrong_summary: None,
            final_summary: None,
            quality_state: RunQuality::Unknown,
            quality_reasons: json!([]),
            attempt_reason: AttemptReason::Original,
            market_match_json: describe_match(request, market),
            evidence_update: None,
            blind_p_hat: None,
            created_at: py::now(),
        };
        self.db.with(|s| {
            let earlier =
                s.query("SELECT id FROM analysis_runs WHERE request_id = $1 LIMIT 1", &[&request.id])?;
            if !earlier.is_empty() {
                analysis.attempt_reason = AttemptReason::IntentionalRerun;
            }
            analysis.insert(s)?;
            ledger::bind_run(s, &self.ctx, analysis.id)?;
            s.commit()
        })?;
        Ok(analysis)
    }
}

fn describe_match(request: &AnalysisRequest, market: Option<&Market>) -> Value {
    let mut found = json!({
        "original_claim": request.input_text,
        "linked_market_id": market.map(|market| &market.polymarket_id),
        "linked_market_title": market.map(|market| &market.title),
    });
    let Some(market) = market else { return found };
    if request.input_type != InputType::CustomClaim {
        found["confidence"] = "exact_identifier".into();
        return found;
    }
    let assessment = matching::assess(&request.input_text, &MarketRecord::from(market));
    let confirmed = is_set(&request.input_payload["confirmed_polymarket_market_id"]);
    found["score"] = assessment.score.into();
    found["confidence"] = if confirmed { "confirmed" } else { assessment.confidence }.into();
    found["reason_codes"] = assessment.reason_codes.into();
    found
}

/// The parse by fixed rules, for when no model answers.
pub fn fallback_rules(request: &AnalysisRequest, market: Option<&Market>) -> RuleParseDraft {
    let question = market.map_or(&request.input_text, |market| &market.title);
    let template = request.template_requested.unwrap_or_else(|| detect_template(question));
    let family = match template {
        TemplateKey::OfficialEvent => ClaimFamily::OfficialEvent,
        TemplateKey::MacroPolicy => ClaimFamily::MacroPolicy,
        TemplateKey::LegalCase => ClaimFamily::LegalCase,
        TemplateKey::NarrativeManual => ClaimFamily::NarrativeManual,
        TemplateKey::GenericManual => ClaimFamily::GenericManual,
    };
    let mut ambiguity_flags = Vec::new();
    if question.to_lowercase().contains(" or ") {
        ambiguity_flags.push("contains_or_clause".to_string());
    }
    if !looks_binary(question) {
        ambiguity_flags.push("question_may_not_be_binary".to_string());
    }
    let clarity = if template == TemplateKey::OfficialEvent { 0.85 } else { 0.68 };
    let clarity = clarity - (ambiguity_flags.len() as f64 * 0.08).min(0.2);
    let clarity_score = py::round(clarity, 2).max(0.35);
    let resolution_risk = py::round((1.0 - clarity_score).max(0.1), 2);

    let expiry = market.and_then(|market| market.expiry_at);
    let deadline_text = request.input_payload["deadline_text"]
        .as_str()
        .map(str::to_string)
        .or_else(|| expiry.map(|expiry| expiry.date_naive().to_string()));
    let has_deadline = deadline_text.as_ref().is_some_and(|text| !text.is_empty());
    let filled = |text: Option<&String>| text.filter(|text| !text.is_empty()).cloned();
    let (yes_condition, no_condition) = conditions(question, family);
    RuleParseDraft {
        question_text: question.clone(),
        event: question.clone(),
        entity_names: entity_names(question),
        action: detect_action(question).into(),
        claim_family: family,
        yes_condition,
        no_condition,
        deadline_text,
        deadline_utc: None,
        starts_utc: None,
        timezone_text: has_deadline.then(|| "UTC".into()),
        resolution_definition: filled(market.and_then(|market| market.rules_text.as_ref()))
            .or_else(|| Some(question.clone())),
        directional_scoring_policy: scoring_policy(family),
        official_resolution_source: filled(market.and_then(|market| market.url.as_ref())),
        fallback_sources: ["Reuters", "AP", "Financial Times"].map(String::from).into(),
        official_domains: official_domains(template).iter().map(ToString::to_string).collect(),
        ambiguity_flags,
        clarity_score,
        resolution_risk,
        suitable_for_auto: template == TemplateKey::OfficialEvent
            && clarity_score >= 0.75
            && resolution_risk <= 0.30,
        template_detected: template,
        search_query: String::new(),
    }
}
