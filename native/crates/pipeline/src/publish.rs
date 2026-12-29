//! Saves the finished analysis and the forecast that the scoreboard later checks.

use ib_core::drafts::BriefDraft;
use ib_core::enums::*;
use ib_core::ledger::{self, derive_quality};
use ib_core::rows::{
    AnalysisRequest, AnalysisRun, ExecutionEvent, PublishedForecast, Recommendation, Snapshot, Source,
};
use ib_core::{Result, progress, py, scoring};
use serde_json::{Map, Value, json};

use crate::forecast::Forecast;
use crate::market::prior;
use crate::{Findings, Run};

impl Run<'_> {
    /// Everything is saved in one step, so a run is either complete or absent.
    pub fn publish(
        &self,
        request: &mut AnalysisRequest,
        found: &Findings,
        mut run: AnalysisRun,
        forecast: &Forecast,
        brief: BriefDraft,
        blind_p_hat: Option<f64>,
    ) -> Result<()> {
        progress::complete(
            request,
            "brief_generation",
            "Summary, caveats, and recommendation language are ready to inspect.",
        );
        progress::complete(request, "complete", "Analysis complete. The research brief and audit are ready.");
        let now = py::now();
        request.template_selected = Some(found.rules.template_detected);
        request.status = RequestStatus::Complete;
        request.error_message = None;
        request.completed_at = Some(now);

        let advice = &forecast.recommendation;
        run.priced_in_risk_label = Some(forecast.priced_in_risk);
        run.numeric_estimate_available = forecast.estimate.is_some();
        run.numeric_estimate_reason = forecast.estimate_note.clone();
        run.qualitative_label = Some(forecast.qualitative_label);
        run.p_hat = forecast.estimate.map(|estimate| estimate.p);
        run.p_low = forecast.estimate.map(|estimate| estimate.low);
        run.p_high = forecast.estimate.map(|estimate| estimate.high);
        run.confidence_label = advice.confidence_label;
        run.recommendation_label = advice.recommendation_label;
        run.final_summary = Some(brief.final_summary);
        run.why_wrong_summary = Some(brief.why_wrong_summary);
        run.evidence_update =
            run.p_hat.zip(run.market_mid_prob).map(|(estimate, price)| py::round(estimate - price, 4));
        run.blind_p_hat = blind_p_hat;
        run.market_match_json["price_history_signal"] = forecast.price_signal.clone();

        self.db.with(|s| {
            request.update(s, &["template_selected", "status", "error_message", "completed_at"])?;
            request.update(s, progress::CHANGED)?;
            Recommendation {
                id: 0,
                analysis_run_id: run.id,
                recommendation_label: advice.recommendation_label,
                confidence_label: advice.confidence_label,
                edge_yes: advice.edge_yes,
                edge_no: advice.edge_no,
                rationale_json: advice.rationale_json.clone(),
                created_at: now,
            }
            .insert(s)?;
            if let Some(market) = found.market {
                Snapshot {
                    id: 0,
                    market_id: market.id,
                    analysis_run_id: Some(run.id),
                    snapshot_type: SnapshotType::T0,
                    yes_bid: market.yes_bid,
                    yes_ask: market.yes_ask,
                    no_bid: market.no_bid,
                    no_ask: market.no_ask,
                    midpoint_yes: prior(found.market),
                    outcome: None,
                    created_at: now,
                }
                .insert(s)?;
            }

            ledger::finalize_stages(s, &self.ctx, request, run.id)?;
            let of_run = "WHERE analysis_run_id = $1 ORDER BY id";
            let events = ExecutionEvent::select(s, of_run, &[&run.id])?;
            let sources = Source::select(s, of_run, &[&run.id])?;
            let has_direction = found.factors.iter().any(scoring::factor_is_scored);
            let (quality, reasons) = quality(&events, &sources, has_direction);
            run.quality_state = quality;
            run.quality_reasons = reasons.into();
            run.update(
                s,
                &[
                    "priced_in_risk_label",
                    "numeric_estimate_available",
                    "numeric_estimate_reason",
                    "qualitative_label",
                    "p_hat",
                    "p_low",
                    "p_high",
                    "confidence_label",
                    "recommendation_label",
                    "final_summary",
                    "why_wrong_summary",
                    "evidence_update",
                    "blind_p_hat",
                    "market_match_json",
                    "quality_state",
                    "quality_reasons",
                ],
            )?;

            let of_request = "SELECT id FROM published_forecasts WHERE request_id = $1 LIMIT 1";
            let is_repeat = !s.query(of_request, &[&request.id])?.is_empty();
            let settings = &self.processor.settings;
            PublishedForecast {
                id: 0,
                analysis_run_id: run.id,
                request_id: request.id,
                market_id: run.market_id,
                published_at: now,
                model_version: format!("{}+{}", settings.openai_model, settings.xai_social_model),
                prompt_versions_json: prompt_versions(&events),
                market_snapshot_json: json!({
                    "yes_bid": found.market.and_then(|market| market.yes_bid),
                    "yes_ask": found.market.and_then(|market| market.yes_ask),
                    "no_bid": found.market.and_then(|market| market.no_bid),
                    "no_ask": found.market.and_then(|market| market.no_ask),
                    "midpoint_yes": run.market_mid_prob,
                }),
                quality_state: quality,
                attempt_reason: run.attempt_reason,
                is_repeat,
                p_hat: run.p_hat,
                market_mid_prob: run.market_mid_prob,
                blind_p_hat,
            }
            .insert(s)?;
            s.commit()
        })
    }
}

fn prompt_versions(events: &[ExecutionEvent]) -> Value {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let versions = events
        .iter()
        .filter_map(|event| Some((filled(&event.task_name)?, filled(&event.prompt_version)?.into())));
    Value::Object(versions.collect::<Map<_, _>>())
}

pub fn quality(
    events: &[ExecutionEvent],
    sources: &[Source],
    has_direction: bool,
) -> (RunQuality, Vec<Value>) {
    let (mut quality, mut reasons) = derive_quality(events, has_direction);
    let is_excluded =
        |source: &&Source| source.exclusion_reason.as_ref().is_some_and(|reason| !reason.is_empty());
    let excluded: Vec<_> = sources.iter().filter(is_excluded).map(|source| source.id).collect();
    if !excluded.is_empty() {
        reasons.push(json!({"code": "retrieval_contamination_rejected", "source_ids": excluded}));
        if quality == RunQuality::Clean {
            quality = RunQuality::Warning;
        }
    }
    let is_usable = |source: &Source| !is_excluded(&source) && source.source_kind != SourceKind::ManualInput;
    let is_web = |source: &Source| {
        matches!(source.source_kind, SourceKind::Official | SourceKind::News | SourceKind::PremiumNews)
    };
    if !sources.iter().any(is_usable) {
        reasons.push(json!({"code": "no_usable_retrieval"}));
        quality = RunQuality::Invalid;
    } else if !sources.iter().any(|source| is_usable(source) && is_web(source)) {
        reasons.push(json!({"code": "no_independent_web_source"}));
        if quality == RunQuality::Clean {
            quality = RunQuality::Warning;
        }
    }
    (quality, reasons)
}
