//! How a finished run reached its forecast, step by step.

use std::collections::{HashMap, HashSet};

use ib_core::enums::*;
use ib_core::rows::{FactClaim, Factor, Market, RuleParse, Source};
use ib_core::scoring::{
    MAX_SOCIAL_EVIDENCE, base_uncertainty, crowd_signal, is_social, logit, social_uncertainty,
};
use ib_core::{deadline, py};
use serde_json::{Value, json};

use crate::report::RunData;

pub fn signed_weight(factor: &Factor) -> f64 {
    let direction = match factor.stance {
        Stance::Yes => 1.0,
        Stance::No => -1.0,
        _ => 0.0,
    };
    py::round(direction * factor.final_weight, 4)
}

fn adjust(list: &mut Vec<Value>, key: &str, label: &str, amount: f64, note: &str) {
    list.push(json!({
        "key": key, "label": label, "amount": amount, "note": note,
        "band": null, "days_remaining": null,
    }));
}

pub fn build(rule: &RuleParse, data: &RunData, market: Option<&Market>) -> Value {
    let RunData { run, sources, facts, factors, social, recommendation, .. } = data;
    let fact_by_id: HashMap<i32, &FactClaim> = facts.iter().map(|fact| (fact.id, fact)).collect();
    let source_by_id: HashMap<i32, &Source> = sources.iter().map(|source| (source.id, source)).collect();
    let signal = crowd_signal(social.as_ref());

    let (mut direct, mut raw_social) = (0.0, 0.0);
    let (mut yes, mut no) = (0, 0);
    let mut contributing = HashSet::new();
    let mut rows = Vec::new();
    for factor in factors {
        let fact = fact_by_id.get(&factor.fact_claim_id);
        let source = fact.and_then(|fact| source_by_id.get(&fact.source_id));
        let signed = if factor.used_in_scoring { signed_weight(factor) } else { 0.0 };
        if factor.used_in_scoring {
            match factor.stance {
                Stance::Yes => yes += 1,
                Stance::No => no += 1,
                _ => {}
            }
            if matches!(factor.stance, Stance::Yes | Stance::No) {
                contributing.extend(fact.map(|fact| fact.source_id));
            }
            let total = if source.is_some_and(|s| is_social(s)) { &mut raw_social } else { &mut direct };
            *total += signed;
        }
        rows.push((
            factor.used_in_scoring,
            signed,
            json!({
                "factor_id": factor.id,
                "fact_claim_id": factor.fact_claim_id,
                "source_title": source.and_then(|source| source.title.as_ref()),
                "source_kind": source.map(|source| source.source_kind),
                "source_tier": source.map(|source| source.source_tier),
                "stance": factor.stance,
                "strength": factor.strength,
                "evidence_role": factor.evidence_role,
                "used_in_scoring": factor.used_in_scoring,
                "exclusion_reason": factor.exclusion_reason,
                "directness": fact.map(|fact| fact.directness),
                "verifier_status": fact.map(|fact| fact.verifier_status),
                "source_weight": factor.source_weight,
                "freshness_multiplier": factor.freshness_multiplier,
                "uniqueness_multiplier": factor.uniqueness_multiplier,
                "template_multiplier": factor.template_multiplier,
                "final_weight": factor.final_weight,
                "signed_contribution": signed,
                "rationale": factor.rationale,
            }),
        ));
    }
    // The largest contributions first, then the evidence that did not count.
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.abs().total_cmp(&a.1.abs())));

    let capped_social = f64::clamp(raw_social, -MAX_SOCIAL_EVIDENCE, MAX_SOCIAL_EVIDENCE);
    let total_evidence = f64::clamp(direct + capped_social + signal.evidence, -2.5, 2.5);
    let prior = run.market_mid_prob;

    let mut adjustments: Vec<Value> = Vec::new();
    let clarity = (0.9 - rule.clarity_score).max(0.0) * 0.12;
    if clarity != 0.0 {
        adjust(
            &mut adjustments,
            "clarity_gap",
            "Clarity gap",
            py::round(clarity, 4),
            "Lower rule clarity widens the range.",
        );
    }
    let risk = rule.resolution_risk * 0.15;
    if risk != 0.0 {
        let note = "Higher resolution risk adds uncertainty to the final range.";
        adjust(&mut adjustments, "resolution_risk", "Resolution risk", py::round(risk, 4), note);
    }
    let deadline = rule.deadline_utc.or(market.and_then(|market| market.expiry_at));
    if let Some(horizon) = deadline::horizon(deadline, py::now()) {
        adjustments.push(horizon.json());
    }
    match run.priced_in_risk_label {
        Some(PricedInRiskLabel::Medium) => adjust(
            &mut adjustments,
            "priced_in_medium",
            "Priced-in risk",
            0.05,
            "The visible evidence may already be partially reflected in the market.",
        ),
        Some(PricedInRiskLabel::High) => adjust(
            &mut adjustments,
            "priced_in_high",
            "Priced-in risk",
            0.10,
            "The market likely reacted to the same information already.",
        ),
        _ => {}
    }
    if !sources
        .iter()
        .any(|s| matches!(s.source_tier, SourceTier::OfficialPrimary | SourceTier::OfficialStatement))
    {
        let note = "The run lacks direct official evidence.";
        adjust(&mut adjustments, "no_official_sources", "No official sources", 0.07, note);
    }
    if sources.iter().any(|source| source.source_kind == SourceKind::ManualSocial) {
        let note = "User-provided social context widens the range slightly.";
        adjust(&mut adjustments, "manual_social", "Manual social reliance", 0.03, note);
    }
    if run.yes_exec_price.is_none() || run.no_exec_price.is_none() || !run.numeric_estimate_available {
        let note = "No executable bid/ask pair was available for a cleaner anchor.";
        adjust(&mut adjustments, "missing_market_prior", "Missing executable market prior", 0.04, note);
    }
    if market.and_then(|market| market.spread).is_some_and(|spread| spread > 0.05) {
        adjust(
            &mut adjustments,
            "wide_spread",
            "Wide spread",
            0.04,
            "A wider spread weakens the market prior.",
        );
    }
    if yes > 0 && no > 0 {
        let note = "Both YES and NO evidence remain live in the factor set.";
        adjust(&mut adjustments, "contradictory_factors", "Contradictory factors", 0.05, note);
    }
    let social_amount = social_uncertainty(social.as_ref());
    if social_amount != 0.0 {
        adjust(
            &mut adjustments,
            "social_narrative",
            "Social narrative modifier",
            py::round(social_amount, 4),
            &signal.reason,
        );
    }
    let base = base_uncertainty(rule.template_detected);
    let added: f64 = adjustments.iter().filter_map(|item| item["amount"].as_f64()).fold(0.0, |a, b| a + b);
    let total_uncertainty = f64::clamp(base + added, 0.05, 0.40);

    let mut confidence = match (run.p_low, run.p_high) {
        (Some(low), Some(high)) => format!(
            "Range width is {:.0} points with {} directional factor(s).",
            py::round((high - low) * 100.0, 0),
            yes + no
        ),
        _ => format!("The run stayed qualitative-only with {} scored directional factor(s).", yes + no),
    };
    if social.as_ref().is_some_and(|social| {
        matches!(social.consensus_label, ConsensusLabel::Mixed | ConsensusLabel::Unclear)
            || matches!(social.narrative_phase, NarrativePhase::Crowded | NarrativePhase::PricedIn)
    }) {
        confidence += " Live X narrative reduced confidence relative to the base range.";
    }

    let recommendation_note = match recommendation {
        None => "Recommendation math will appear after scoring finishes.".to_string(),
        Some(row) if row.recommendation_label == RecommendationLabel::AnalysisOnly => {
            row.rationale_json["reason"]
                .as_str()
                .unwrap_or("No executable market was available, so the output remains analysis-only.")
                .to_string()
        }
        Some(_) if !run.numeric_estimate_available => format!(
            "Model probability is shown for transparency, but the numeric estimate remained unapproved because {}.",
            run.numeric_estimate_reason
                .as_deref()
                .filter(|reason| !reason.is_empty())
                .unwrap_or("the directional evidence did not clear the numeric threshold")
        ),
        Some(row) => format!(
            "YES edge compares p_low to yes ask, and NO edge compares 1 - p_high to no ask. The chosen label is {}.",
            row.recommendation_label.as_str().replace('_', " ")
        ),
    };

    let count = |kind| sources.iter().filter(|source| source.source_kind == kind).count();
    json!({
        "rule_interpretation": {
            "template": rule.template_detected,
            "claim_family": rule.claim_family,
            "action": rule.action,
            "yes_condition": rule.yes_condition,
            "no_condition": rule.no_condition,
            "deadline_text": rule.deadline_text,
            "deadline_utc": rule.deadline_utc.map(py::json_time),
            "deadline_provenance": rule.deadline_provenance,
            "resolution_definition": rule.resolution_definition,
            "clarity_score": rule.clarity_score,
            "resolution_risk": rule.resolution_risk,
        },
        "source_lanes": {
            "official": count(SourceKind::Official),
            "news": count(SourceKind::News),
            "premium": count(SourceKind::PremiumNews),
            "live_social": count(SourceKind::LiveSocial),
            "manual_social": count(SourceKind::ManualSocial),
            "manual_input": count(SourceKind::ManualInput),
            "total": sources.len(),
            "contributing_sources": contributing.len(),
        },
        "social_modifier": social.as_ref().map(|social| json!({
            "consensus_label": social.consensus_label,
            "consensus_strength": social.consensus_strength,
            "narrative_phase": social.narrative_phase,
            "summary": social.summary,
            "broad_posts_sampled": social.broad_posts_sampled,
            "trusted_accounts_count": social.trusted_accounts_count,
            "crowd_signal_direction": signal.direction,
            "crowd_signal_evidence": signal.evidence,
            "crowd_signal_uncertainty": signal.uncertainty,
            "crowd_signal_reason": signal.reason,
        })),
        "probability": {
            "numeric_estimate_available": run.numeric_estimate_available,
            "numeric_estimate_reason": run.numeric_estimate_reason,
            "prior_probability": prior,
            "prior_logit": prior.map(|prior| py::round(logit(Some(prior)), 4)),
            "non_social_evidence": py::round(direct, 4),
            "raw_social_evidence": py::round(raw_social, 4),
            "capped_social_evidence": py::round(capped_social, 4),
            "crowd_signal_evidence": signal.evidence,
            "total_evidence": py::round(total_evidence, 4),
            "p_hat": run.p_hat,
            "evidence_update": run.evidence_update,
            "blind_p_hat": run.blind_p_hat,
            "price_history_signal": run.market_match_json.get("price_history_signal").unwrap_or(&json!({})),
        },
        "uncertainty": {
            "base_uncertainty": py::round(base, 4),
            "adjustments": adjustments,
            "total_uncertainty": py::round(total_uncertainty, 4),
            "p_low": run.p_low,
            "p_high": run.p_high,
        },
        "recommendation_math": {
            "yes_exec_price": run.yes_exec_price,
            "no_exec_price": run.no_exec_price,
            "friction_buffer": recommendation.as_ref().map(|row| &row.rationale_json["friction_buffer"]),
            "edge_yes": recommendation.as_ref().and_then(|row| row.edge_yes),
            "edge_no": recommendation.as_ref().and_then(|row| row.edge_no),
            "chosen_label": recommendation.as_ref().map(|row| row.recommendation_label),
            "note": recommendation_note,
        },
        "confidence": {"final_label": run.confidence_label, "reason": confidence},
        "factor_contributions": rows.into_iter().map(|(_, _, row)| row).collect::<Vec<_>>(),
    })
}
