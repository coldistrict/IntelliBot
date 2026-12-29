//! Combines the market price and the scored factors into a probability with a range.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use ib_core::drafts::RecommendationDraft;
use ib_core::enums::*;
use ib_core::rows::{AnalysisRequest, FactClaim, Factor, MarketPricePoint, SocialIntelSummary, Source};
use ib_core::{Result, deadline, progress, py, scoring};
use serde_json::{Value, json};

use crate::factors::hours_since;
use crate::market::prior;
use crate::{Evidence, Findings, Run};

const MAX_EVIDENCE: f64 = 2.5;
/// Subtracted from every edge for fees and slippage.
const FRICTION: f64 = 0.02;

pub struct Forecast {
    pub recommendation: RecommendationDraft,
    pub priced_in_risk: PricedInRiskLabel,
    pub price_signal: Value,
    /// `None` when the evidence is too weak or balanced for a number.
    pub estimate: Option<Estimate>,
    pub estimate_note: Option<String>,
    pub qualitative_label: QualitativeLabel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub p: f64,
    pub low: f64,
    pub high: f64,
}

impl Run<'_> {
    pub fn estimate(&self, request: &mut AnalysisRequest, found: &Findings) -> Result<Forecast> {
        progress::running(
            request,
            "probability_estimation",
            "Applying factor weights, uncertainty adjustments, and market context.",
        );
        self.save(request)?;
        let prices = match found.market {
            Some(market) => self.db.with(|s| {
                MarketPricePoint::select(
                    s,
                    "WHERE market_id = $1 AND outcome = 'yes' ORDER BY observed_at, id",
                    &[&market.id],
                )
            })?,
            None => Vec::new(),
        };
        let forecast = score(found, &prices, py::now());

        let scored = found.factors.iter().filter(|factor| factor.used_in_scoring).count();
        let result = match forecast.estimate {
            Some(estimate) => format!(
                "into a YES {} / NO {} estimate.",
                py::percent(Some(estimate.p)),
                py::percent(Some(1.0 - estimate.p))
            ),
            None => format!(
                "and returned a qualitative-only assessment ({}).",
                forecast.qualitative_label.as_str().replace('_', " ")
            ),
        };
        progress::complete(request, "probability_estimation", &format!("Scored {scored} factor(s) {result}"));
        self.save(request)?;
        Ok(forecast)
    }
}

pub fn score(found: &Findings, prices: &[MarketPricePoint], now: DateTime<Utc>) -> Forecast {
    let clamp = |evidence: f64| evidence.clamp(-MAX_EVIDENCE, MAX_EVIDENCE);
    let fact_by_id: HashMap<i32, &FactClaim> = found.facts.iter().map(|(fact, _)| (fact.id, fact)).collect();
    let source_by_id: HashMap<i32, &Source> =
        found.facts.iter().map(|(_, source)| (source.id, *source)).collect();
    let crowd = scoring::crowd_signal(found.social).evidence;
    let evidence = clamp(scoring::capped_evidence(found.factors, &fact_by_id, &source_by_id));
    let evidence = clamp(evidence + crowd);

    let (priced_in_risk, price_signal) = priced_in(prices, found.evidence, found.social, now);
    let uncertainty = uncertainty(found, priced_in_risk, now);
    let p = scoring::sigmoid(scoring::logit(prior(found.market)) + evidence);
    // Keep the usual 1%–99% limits unless they would exclude the estimate itself.
    let estimate = Estimate {
        p: py::round(p, 4),
        low: py::round(p.min(0.01).max(p - uncertainty), 4),
        high: py::round(p.max(0.99).min(p + uncertainty), 4),
    };

    let confidence = social_confidence(confidence(&estimate, found.factors), found.social);
    let qualitative_label = qualitative_label(found.factors, evidence);
    let (is_available, estimate_note) = numeric_gate(found, evidence, crowd);
    let estimate = is_available.then_some(estimate);
    let recommendation =
        recommend(found, estimate, estimate_note.as_deref(), confidence, priced_in_risk, qualitative_label);
    Forecast { recommendation, priced_in_risk, price_signal, estimate, estimate_note, qualitative_label }
}

fn uncertainty(found: &Findings, risk: PricedInRiskLabel, now: DateTime<Utc>) -> f64 {
    let (rules, market) = (found.rules, found.market);
    let mut total = scoring::base_uncertainty(rules.template_detected);
    total += (0.9 - rules.clarity_score).max(0.0) * 0.12;
    total += rules.resolution_risk * 0.15;
    total += match risk {
        PricedInRiskLabel::Low => 0.0,
        PricedInRiskLabel::Medium => 0.05,
        PricedInRiskLabel::High => 0.10,
    };
    let is_official = |tier| matches!(tier, SourceTier::OfficialPrimary | SourceTier::OfficialStatement);
    if !found.evidence.iter().any(|item| is_official(item.source.source_tier)) {
        total += 0.07;
    }
    if found.evidence.iter().any(|item| item.source.source_kind == SourceKind::ManualSocial) {
        total += 0.03;
    }
    if !market.is_some_and(|market| market.yes_ask.is_some() && market.no_ask.is_some()) {
        total += 0.04;
    }
    if market.and_then(|market| market.spread).is_some_and(|spread| spread > 0.05) {
        total += 0.04;
    }
    if scoring::has_contradiction(found.factors) {
        total += 0.05;
    }
    total += scoring::social_uncertainty(found.social);
    let deadline = rules.deadline_utc.or_else(|| market.and_then(|market| market.expiry_at));
    if let Some(horizon) = deadline::horizon(deadline, now) {
        total += horizon.amount;
    }
    total.clamp(0.05, 0.40)
}

/// Whether the price may already contain the evidence, and what that is based on.
pub fn priced_in(
    prices: &[MarketPricePoint],
    evidence: &[Evidence],
    social: Option<&SocialIntelSummary>,
    now: DateTime<Utc>,
) -> (PricedInRiskLabel, Value) {
    let from_social = match social.map(|summary| summary.narrative_phase) {
        Some(NarrativePhase::PricedIn) => Some(PricedInRiskLabel::High),
        Some(NarrativePhase::Crowded) => Some(PricedInRiskLabel::Medium),
        _ => None,
    };
    if let Some(risk) = from_social {
        return (risk, json!({"basis": "social_narrative", "attributed": true}));
    }
    let newest = evidence
        .iter()
        .map(|item| &item.source)
        .filter(|source| source.source_kind != SourceKind::ManualInput)
        .map(|source| source.published_at.unwrap_or(source.fetched_at))
        .max();
    let Some(newest) = newest else {
        return (PricedInRiskLabel::Medium, json!({"basis": "missing_evidence_time", "attributed": false}));
    };
    let (before, after) = prices.split_at(prices.partition_point(|point| point.observed_at <= newest));
    if let (Some(before), Some(after)) = (before.last(), after.last()) {
        return price_signal(before.price, after.price, newest);
    }
    let risk = match hours_since(newest, now) {
        ..=6.0 => PricedInRiskLabel::Low,
        ..=24.0 => PricedInRiskLabel::Medium,
        _ => PricedInRiskLabel::High,
    };
    (risk, json!({"basis": "source_age_fallback", "attributed": false}))
}

fn price_signal(before: f64, after: f64, newest: DateTime<Utc>) -> (PricedInRiskLabel, Value) {
    let movement = py::round(after - before, 4);
    let risk = match movement.abs() {
        0.05.. => PricedInRiskLabel::High,
        0.02.. => PricedInRiskLabel::Medium,
        _ => PricedInRiskLabel::Low,
    };
    let moved = risk != PricedInRiskLabel::Low;
    let signal = json!({
        "basis": "polymarket_price_history",
        "risk": risk,
        "attributed": moved,
        "evidence_published_at": py::isoformat(newest),
        "price_before": before,
        "price_after": after,
        "movement": movement,
        "reason": if moved {
            "The market moved after the newest retained evidence was published."
        } else {
            "No material move followed the newest retained evidence."
        },
    });
    (risk, signal)
}

fn confidence(estimate: &Estimate, factors: &[Factor]) -> ConfidenceLabel {
    let width = estimate.high - estimate.low;
    // Indications alone are no reason for confidence.
    let is_proof = |factor: &&Factor| scoring::factor_is_scored(factor) && !scoring::is_indication(factor);
    let directional = factors.iter().filter(is_proof).count();
    if width <= 0.18 && directional >= 2 {
        ConfidenceLabel::High
    } else if width <= 0.32 && directional >= 1 {
        ConfidenceLabel::Medium
    } else {
        ConfidenceLabel::Low
    }
}

/// One step less confidence when the crowd is split or the story is already crowded.
fn social_confidence(confidence: ConfidenceLabel, social: Option<&SocialIntelSummary>) -> ConfidenceLabel {
    let is_doubtful = social.is_some_and(|summary| {
        matches!(summary.consensus_label, ConsensusLabel::Mixed | ConsensusLabel::Unclear)
            || matches!(summary.narrative_phase, NarrativePhase::Crowded | NarrativePhase::PricedIn)
    });
    match confidence {
        ConfidenceLabel::High if is_doubtful => ConfidenceLabel::Medium,
        ConfidenceLabel::Medium if is_doubtful => ConfidenceLabel::Low,
        _ => confidence,
    }
}

pub fn qualitative_label(factors: &[Factor], evidence: f64) -> QualitativeLabel {
    let count = |stance| {
        factors.iter().filter(|factor| scoring::factor_is_scored(factor) && factor.stance == stance).count()
    };
    let (yes, no) = (count(Stance::Yes), count(Stance::No));
    if evidence.abs() < 0.025 {
        return if yes + no > 0 { QualitativeLabel::Mixed } else { QualitativeLabel::InsufficientBasis };
    }
    if yes + no >= 2 && yes.abs_diff(no) <= 1 && evidence.abs() < 0.14 {
        QualitativeLabel::Mixed
    } else if evidence > 0.0 {
        QualitativeLabel::LeansYes
    } else {
        QualitativeLabel::LeansNo
    }
}

/// Whether the evidence carries a number, and the reasons to doubt it.
pub fn numeric_gate(found: &Findings, evidence: f64, crowd: f64) -> (bool, Option<String>) {
    let scored: HashSet<i32> = found
        .factors
        .iter()
        .filter(|factor| scoring::factor_is_scored(factor))
        .map(|factor| factor.fact_claim_id)
        .collect();
    let has_crowd = crowd.abs() >= 0.025;
    if scored.is_empty() && !has_crowd {
        let reason = "no directional source or crowd signal was strong enough to estimate";
        return (false, Some(reason.into()));
    }
    let only_indications = !found
        .factors
        .iter()
        .any(|factor| scoring::factor_is_scored(factor) && !scoring::is_indication(factor));
    if only_indications && !has_crowd && prior(found.market).is_none() {
        // They are weighted to correct a price. From 50% they would only lead to about 50%.
        let reason =
            "no fact settles the question, and without a market price there is no number to start from";
        return (false, Some(reason.into()));
    }
    if evidence.abs() < 0.02 {
        return (false, Some("net directional evidence is effectively balanced".into()));
    }

    let sources: HashMap<i32, &Source> = found
        .facts
        .iter()
        .filter(|(fact, _)| scored.contains(&fact.id))
        .map(|(_, source)| (source.id, *source))
        .collect();
    let mut cautions = Vec::new();
    if only_indications && !scored.is_empty() {
        cautions.push("the scored facts make one side more likely but none settles the question");
    }
    if scored.len() < 2 {
        cautions.push(if has_crowd {
            "estimate leans on broad X crowd flow because fewer than two scored source factors were available"
        } else {
            "estimate is based on a single scored directional factor"
        });
    }
    if sources.len() < 2 && !has_crowd {
        cautions.push("directional case relies on fewer than two distinct sources");
    }
    let qualifies = |source: &Source| {
        !scoring::is_social(source)
            && matches!(
                source.source_tier,
                SourceTier::OfficialPrimary
                    | SourceTier::OfficialStatement
                    | SourceTier::ExpertAnalysis
                    | SourceTier::ReputableNews
            )
    };
    if !has_crowd && !sources.values().any(|source| qualifies(source)) {
        cautions.push("no qualifying non-social directional source was available");
    }
    if evidence.abs() < 0.10 {
        cautions.push("net directional evidence is light");
    }
    let contextual = found.factors.iter().filter(|factor| !factor.used_in_scoring).count();
    if contextual > scored.len() * 2 {
        cautions.push("contextual facts still dominate the evidence mix");
    }
    let note = (!cautions.is_empty())
        .then(|| format!("Decision estimate shown with low confidence: {}", cautions.join("; ")));
    (true, note)
}

pub fn recommend(
    found: &Findings,
    estimate: Option<Estimate>,
    note: Option<&str>,
    confidence_label: ConfidenceLabel,
    risk: PricedInRiskLabel,
    qualitative_label: QualitativeLabel,
) -> RecommendationDraft {
    let prices = found.market.and_then(|market| Some((market.yes_ask?, market.no_ask?)));
    let (Some(estimate), Some((yes_ask, no_ask))) = (estimate, prices) else {
        let reason = note.unwrap_or("No executable market prices were available for edge evaluation.");
        return RecommendationDraft {
            recommendation_label: RecommendationLabel::AnalysisOnly,
            confidence_label,
            qualitative_label: Some(qualitative_label),
            edge_yes: None,
            edge_no: None,
            rationale_json: json!({"reason": reason, "qualitative_label": qualitative_label}),
        };
    };
    let edge_yes = py::round(estimate.low - yes_ask - FRICTION, 4);
    let edge_no = py::round((1.0 - estimate.high) - no_ask - FRICTION, 4);
    let supported =
        found.facts.iter().filter(|(fact, _)| fact.verifier_status == VerifierStatus::Supported).count();
    let recommendation_label = if supported == 0 {
        RecommendationLabel::NeedsMoreResearch
    } else if risk == PricedInRiskLabel::High {
        RecommendationLabel::NoEdge
    } else if edge_yes > 0.0 {
        RecommendationLabel::LeanYes
    } else if edge_no > 0.0 {
        RecommendationLabel::LeanNo
    } else if confidence_label == ConfidenceLabel::Low {
        RecommendationLabel::NeedsMoreResearch
    } else {
        RecommendationLabel::NoEdge
    };
    RecommendationDraft {
        recommendation_label,
        confidence_label,
        qualitative_label: Some(qualitative_label),
        edge_yes: Some(edge_yes),
        edge_no: Some(edge_no),
        rationale_json: json!({
            "friction_buffer": FRICTION,
            "supported_fact_count": supported,
            "priced_in_risk": risk,
        }),
    }
}
