//! A second probability from the evidence alone. The model never sees the market here, so the
//! scoreboard can compare the two on resolved questions. It never changes the forecast.

use chrono::{DateTime, Utc};
use ib_core::drafts::{BLIND_PROMPT_VERSION, BlindProbabilityDraft, Draft};
use ib_core::enums::{EvidenceRole, SourceKind, VerifierStatus};
use ib_core::ports::ModelCall;
use ib_core::rows::{FactClaim, Factor, Source};
use ib_core::{Error, Result, py, scoring};

use crate::text::pattern;
use crate::topic::Topic;
use crate::{Findings, Run};

/// Single answers vary from call to call, so several are averaged.
const SAMPLES: usize = 5;
const MIN_SAMPLES: usize = 3;

impl Run<'_> {
    pub fn blind_probability(&self, found: &Findings) -> Result<Option<f64>> {
        let openai = &*self.processor.openai;
        if !openai.is_configured() {
            return Ok(None);
        }
        let prompt = blind_prompt(found);
        let call = ModelCall {
            reasoning_effort: "medium",
            ..ModelCall::new::<BlindProbabilityDraft>(
                "blind_probability",
                BLIND_PROMPT_VERSION,
                "You are an independent probabilistic forecaster. Return calibrated JSON only.",
                &prompt,
            )
        };
        let answers = openai.samples(&self.db, &self.ctx, &call, SAMPLES).and_then(|answers| {
            if answers.len() < MIN_SAMPLES {
                return Err(Error::runtime("Too few blind estimates succeeded to average."));
            }
            let read = |answer| BlindProbabilityDraft::read(answer).map(|draft| draft.p_yes);
            answers
                .into_iter()
                .map(read)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|text| Error::provider("ValidationError", text))
        });
        match answers {
            Ok(answers) => {
                let average = py::sum(answers.iter().copied()) / answers.len() as f64;
                Ok(Some(py::round(average.clamp(0.001, 0.999), 4)))
            }
            // The ledger already has the reason. An optional estimate must not fail a run
            // whose forecast and brief are finished.
            Err(Error::Budget(_)) => Ok(None),
            Err(error) => {
                self.record_fallback(openai, call.task_name, Some(error))?;
                Ok(None)
            }
        }
    }
}

pub fn blind_prompt(found: &Findings) -> String {
    let rules = found.rules;
    let mut lines = vec![
        format!("question: {}", rules.question_text),
        format!("yes_condition: {}", rules.yes_condition),
        format!("no_condition: {}", rules.no_condition),
    ];
    lines.extend(Topic::new(rules).dates());
    let facts = || {
        let claims = found.factors.iter().filter_map(|factor| {
            let (fact, source) = found.facts.iter().find(|(fact, _)| fact.id == factor.fact_claim_id)?;
            Some((factor, fact, *source))
        });
        claims.filter(|(_, fact, _)| !names_a_price(&rules.question_text, &fact.normalized_fact))
    };
    let scored =
        facts().filter(|(factor, ..)| scoring::factor_is_scored(factor)).map(|(factor, fact, source)| {
            let kind = if scoring::is_indication(factor) { "indication" } else { "direct" };
            let judged = format!("kind={kind} stance={} strength={} ", factor.stance, factor.strength);
            evidence_line(&judged, fact, source)
        });
    let context = facts().filter(|(factor, fact, source)| is_context(factor, fact, source));
    let context = context.map(|(_, fact, source)| evidence_line("", fact, source));
    let sections: [(&str, Vec<String>); 2] = [
        ("verified_evidence:", scored.collect()),
        ("context (not judged to favor a side):", context.collect()),
    ];
    for (title, facts) in sections {
        lines.push(title.into());
        lines.extend(if facts.is_empty() { vec!["- none gathered".into()] } else { facts });
    }
    lines.extend(
        [
            "",
            "Estimate the probability that this question resolves YES.",
            "Use only the resolution conditions, the facts above, and your general knowledge.",
            "Several lines may report the same thing. Count it once.",
            "Compare each date with today and with the period of the question. What happened before \
             events_count_from cannot fulfill a condition.",
            "Never use market prices, betting odds, or crowd forecasts; if any evidence line \
             mentions them, disregard those mentions entirely.",
        ]
        .map(String::from),
    );
    lines.join("\n")
}

fn evidence_line(judged: &str, fact: &FactClaim, source: &Source) -> String {
    let day =
        |time: Option<DateTime<Utc>>| time.map_or("unknown".into(), |time| time.date_naive().to_string());
    format!(
        "- {judged}event_date={} published={} source_tier={} fact: {}",
        day(fact.event_date),
        day(source.published_at),
        source.source_tier,
        fact.normalized_fact
    )
}

/// Whether an unscored fact helps to judge the question. The question itself and the mood do not.
fn is_context(factor: &Factor, fact: &FactClaim, source: &Source) -> bool {
    !factor.used_in_scoring
        && fact.verifier_status != VerifierStatus::Rejected
        && factor.evidence_role != EvidenceRole::Sentiment
        && matches!(source.source_kind, SourceKind::Official | SourceKind::News | SourceKind::PremiumNews)
}

/// Whether a fact tells what others would bet on the outcome, unless the question asks about that.
pub fn names_a_price(question: &str, fact: &str) -> bool {
    pattern!(
        PRICE,
        r"\b(?:odds|betting|bettors?|bookmakers?|sportsbooks?|prediction[ -]markets?|polymarket|kalshi|fedwatch|implied probabilit(?:y|ies)|pric(?:ed|ing) in|fed(?:eral)? funds futures|(?:markets?|traders|investors) (?:now )?(?:prices? in|sees?|expects?|assigns?|bets?))\b"
    );
    let question = question.to_lowercase();
    PRICE.find_iter(&fact.to_lowercase()).any(|found| !question.contains(found.as_str()))
}
