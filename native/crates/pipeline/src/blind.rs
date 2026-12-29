//! A second probability from the evidence alone. The model never sees the market here, so the
//! scoreboard can compare the two on resolved questions. It never changes the forecast.

use ib_core::drafts::{BLIND_PROMPT_VERSION, BlindProbabilityDraft, Draft};
use ib_core::ports::ModelCall;
use ib_core::{Error, Result, py, scoring};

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
        format!("deadline_utc: {}", rules.deadline_utc.map_or("unknown".into(), py::isoformat)),
        format!("today_utc: {}", py::now().date_naive()),
        "verified_evidence:".into(),
    ];
    let first = lines.len();
    for factor in found.factors.iter().filter(|factor| scoring::factor_is_scored(factor)) {
        let Some((fact, source)) = found.facts.iter().find(|(fact, _)| fact.id == factor.fact_claim_id)
        else {
            continue;
        };
        lines.push(format!(
            "- stance={} strength={} source_tier={} fact: {}",
            factor.stance, factor.strength, source.source_tier, fact.normalized_fact
        ));
    }
    if lines.len() == first {
        lines.push("- none gathered".into());
    }
    lines.extend(
        [
            "",
            "Estimate the probability that this question resolves YES.",
            "Use only the resolution conditions, the evidence above, and your general knowledge.",
            "Never use market prices, betting odds, or crowd forecasts; if any evidence line \
             mentions them, disregard those mentions entirely.",
        ]
        .map(String::from),
    );
    lines.join("\n")
}
