//! Writes the short text that explains the forecast.

use ib_core::drafts::BriefDraft;
use ib_core::enums::Stance;
use ib_core::ports::ModelCall;
use ib_core::rows::Factor;
use ib_core::{Result, py, scoring};
use serde_json::{Value, json};

use crate::forecast::Forecast;
use crate::{Findings, Run};

impl Run<'_> {
    pub fn write_brief(&self, found: &Findings, forecast: &Forecast) -> Result<BriefDraft> {
        let context = brief_context(found, forecast);
        let prompt = crate::fill(include_str!("../prompts/final_brief_v1.txt"), &context);
        let call = ModelCall::new::<BriefDraft>(
            "final_brief",
            "final_brief_v1",
            "Return concise JSON only.",
            &prompt,
        );
        let answer = self.ask(&*self.processor.openai, &call, true)?;
        Ok(answer.unwrap_or_else(|| fallback_brief(found, forecast)))
    }
}

/// The first two scored factors for one side.
fn scored(factors: &[Factor], stance: Stance) -> Vec<&Option<String>> {
    let is_scored = |factor: &&Factor| factor.used_in_scoring && factor.stance == stance;
    factors.iter().filter(is_scored).take(2).map(|factor| &factor.rationale).collect()
}

pub fn brief_context(found: &Findings, forecast: &Forecast) -> Vec<String> {
    fn or<'a>(text: Option<&'a str>, other: &'a str) -> &'a str {
        text.filter(|text| !text.is_empty()).unwrap_or(other)
    }
    let number = |value: Option<f64>| value.map_or("None".into(), py::float);
    let Findings { rules, market, evidence, social, factors, .. } = *found;
    let estimate = forecast.estimate;
    let p = estimate.map(|estimate| estimate.p);
    let read = match p {
        None => "no numeric YES probability",
        Some(p) if p > 0.5 => "YES is more likely",
        Some(p) if p < 0.5 => "NO is more likely",
        Some(_) => "coin flip",
    };
    let has_text = |text: &&Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
    let first_of = |a, b| if has_text(&a) { a } else { b };
    let sources: Vec<_> =
        evidence.iter().map(|item| first_of(&item.source.title, &item.source.url)).collect();
    let contextual: Vec<_> = factors
        .iter()
        .filter(|factor| !factor.used_in_scoring)
        .take(4)
        .map(|factor| first_of(&factor.exclusion_reason, &factor.rationale))
        .collect();
    let crowd = scoring::crowd_signal(social);
    let themes = social.map_or(json!([]), |summary| summary.key_themes.clone());
    let list = |list: Value| py::repr(&list);
    vec![
        format!("question: {}", rules.question_text),
        format!("template: {}", rules.template_detected),
        format!("claim_family: {}", rules.claim_family),
        format!("yes_condition: {}", rules.yes_condition),
        format!("no_condition: {}", rules.no_condition),
        format!("market_title: {}", market.map_or("n/a", |market| &market.title)),
        format!("numeric_estimate_available: {}", py::repr(&estimate.is_some().into())),
        format!("numeric_estimate_reason: {}", or(forecast.estimate_note.as_deref(), "n/a")),
        format!("qualitative_label: {}", forecast.qualitative_label),
        format!("p_hat_yes_probability: {}", number(p)),
        format!("p_no_probability: {}", number(p.map(|p| py::round(1.0 - p, 4)))),
        format!("numeric_decision_read: {read}"),
        format!("p_low: {}", number(estimate.map(|estimate| estimate.low))),
        format!("p_high: {}", number(estimate.map(|estimate| estimate.high))),
        format!("confidence: {}", forecast.recommendation.confidence_label),
        format!("recommendation: {}", forecast.recommendation.recommendation_label),
        format!("priced_in_risk: {}", forecast.priced_in_risk),
        format!("sources: {}", list(json!(sources))),
        format!("scored_yes_factors: {}", list(json!(scored(factors, Stance::Yes)))),
        format!("scored_no_factors: {}", list(json!(scored(factors, Stance::No)))),
        format!("contextual_factors: {}", list(json!(contextual))),
        format!("social_summary: {}", social.map_or("none", |summary| &summary.summary)),
        format!("social_themes: {}", list(themes)),
        format!("crowd_signal_evidence: {}", py::float(crowd.evidence)),
        format!("crowd_signal_reason: {}", crowd.reason),
    ]
}

pub fn fallback_brief(found: &Findings, forecast: &Forecast) -> BriefDraft {
    let question = &found.rules.question_text;
    let reasons = |stance| {
        let reasons: Vec<_> = scored(found.factors, stance)
            .into_iter()
            .flatten()
            .filter(|reason| !reason.is_empty())
            .map(String::as_str)
            .collect();
        if reasons.is_empty() { "limited evidence so far".to_string() } else { reasons.join(" | ") }
    };
    let (yes, no) = (reasons(Stance::Yes), reasons(Stance::No));
    let crowd = scoring::crowd_signal(found.social);
    let final_summary = if let Some(estimate) = forecast.estimate {
        let mut summary = format!(
            "{question} is currently assessed at YES {} / NO {}. \
             Top YES evidence: {yes}. Top NO evidence: {no}.",
            py::percent(Some(estimate.p)),
            py::percent(Some(1.0 - estimate.p)),
        );
        if crowd.evidence != 0.0 {
            summary += &format!(" Crowd signal: {}", crowd.reason);
        }
        summary
    } else {
        format!(
            "{question} currently reads as {}. Scored YES evidence: {yes}. Scored NO evidence: {no}. \
             Crowd signal: {} No numeric estimate is shown because {}.",
            forecast.qualitative_label.as_str().replace('_', " "),
            crowd.reason,
            forecast.estimate_note.as_deref().unwrap_or_default(),
        )
    };
    let why_wrong_summary = format!(
        "This could be wrong if the resolution wording is looser than expected, \
         if new official information arrives after the current sources, or if \
         the market has already priced in the visible evidence ({} risk).",
        forecast.priced_in_risk
    );
    BriefDraft { final_summary, why_wrong_summary }
}
