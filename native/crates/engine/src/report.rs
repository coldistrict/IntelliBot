//! Everything the app shows about one analysis: the summary line, the report, its progress.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use ib_core::enums::*;
use ib_core::progress::{self, public_failure_note, snapshot};
use ib_core::rows::*;
use ib_core::{Result, Session, fields, py, social_trust};
use serde_json::{Map, Value, json};

use crate::audit::{self, signed_weight};

/// A run with the rows that belong to it.
pub struct RunData {
    pub run: AnalysisRun,
    pub recommendation: Option<Recommendation>,
    pub social: Option<SocialIntelSummary>,
    pub sources: Vec<Source>,
    pub documents: Vec<Document>,
    pub passages: Vec<Passage>,
    pub facts: Vec<FactClaim>,
    pub factors: Vec<Factor>,
    pub reviews: Vec<Review>,
}

impl RunData {
    pub fn load(s: &mut Session, run: AnalysisRun) -> Result<Self> {
        const OF_RUN: &str = "WHERE analysis_run_id = $1 ORDER BY id";
        let id = run.id;
        Ok(Self {
            recommendation: Recommendation::select(s, OF_RUN, &[&id])?.pop(),
            social: SocialIntelSummary::select(s, OF_RUN, &[&id])?.pop(),
            sources: Source::select(s, OF_RUN, &[&id])?,
            documents: Document::select(s, OF_RUN, &[&id])?,
            passages: Passage::select(s, OF_RUN, &[&id])?,
            facts: FactClaim::select(s, OF_RUN, &[&id])?,
            factors: Factor::select(s, OF_RUN, &[&id])?,
            reviews: Review::select(s, OF_RUN, &[&id])?,
            run,
        })
    }
}

/// The row with the latest time, or the first of them on a tie. `rows` must be in id order.
fn latest<T>(rows: impl IntoIterator<Item = T>, time: impl Fn(&T) -> DateTime<Utc>) -> Option<T> {
    rows.into_iter().reduce(|best, row| if time(&row) > time(&best) { row } else { best })
}

/// While a rerun is going, results of the previous attempt are not shown as its own.
fn belongs_to_attempt(request: &AnalysisRequest, created_at: DateTime<Utc>) -> bool {
    request.started_at.is_some_and(|start| created_at >= start)
}

pub fn current_rule_parse(s: &mut Session, request: &AnalysisRequest) -> Result<Option<RuleParse>> {
    let rows = RuleParse::select(s, "WHERE analysis_request_id = $1 ORDER BY id", &[&request.id])?;
    Ok(latest(rows, |row| row.created_at).filter(|row| {
        request.status == RequestStatus::Complete || belongs_to_attempt(request, row.created_at)
    }))
}

pub fn current_run(s: &mut Session, request: &AnalysisRequest) -> Result<Option<AnalysisRun>> {
    Ok(current_runs(s, std::slice::from_ref(request))?.remove(&request.id))
}

/// The run to show for each request: its last finished one, or the one now in progress.
pub fn current_runs(s: &mut Session, requests: &[AnalysisRequest]) -> Result<HashMap<i32, AnalysisRun>> {
    let ids: Vec<i32> = requests.iter().map(|request| request.id).collect();
    let runs = AnalysisRun::select(s, "WHERE request_id = ANY($1) ORDER BY id", &[&ids])?;
    let with_results: Vec<i32> = s
        .query(
            "SELECT id FROM analysis_runs r WHERE request_id = ANY($1) AND (final_summary <> '' \
             OR p_hat IS NOT NULL OR EXISTS (SELECT 1 FROM recommendations WHERE analysis_run_id = r.id) \
             OR EXISTS (SELECT 1 FROM factors WHERE analysis_run_id = r.id))",
            &[&ids],
        )?
        .iter()
        .map(|row| row.get(0))
        .collect();
    let mut current = HashMap::new();
    for request in requests {
        let own = || runs.iter().filter(|run| run.request_id == request.id);
        let last = latest(own(), |run| run.created_at);
        let shown = if request.status == RequestStatus::Complete {
            latest(own().filter(|run| with_results.contains(&run.id)), |run| run.created_at).or(last)
        } else {
            last.filter(|run| belongs_to_attempt(request, run.created_at))
        };
        current.extend(shown.map(|run| (request.id, run.clone())));
    }
    Ok(current)
}

fn finished_run<'a>(request: &AnalysisRequest, run: Option<&'a AnalysisRun>) -> Option<&'a AnalysisRun> {
    run.filter(|_| request.status == RequestStatus::Complete)
}

/// The line shown in lists. `runs` comes from `current_runs`.
pub fn summaries(
    s: &mut Session,
    requests: &[AnalysisRequest],
    runs: &HashMap<i32, AnalysisRun>,
) -> Result<Vec<Value>> {
    let run_ids: Vec<i32> = runs.values().map(|run| run.id).collect();
    let mut counts: HashMap<i32, (i64, i64, f64)> = HashMap::new();
    for row in s.query(
        "SELECT r.id, (SELECT count(*) FROM reviews WHERE analysis_run_id = r.id), \
         (SELECT count(*) FROM journal_events WHERE analysis_run_id = r.id), \
         ARRAY(SELECT estimated_cost_usd FROM execution_events \
          WHERE analysis_run_id = r.id ORDER BY id) FROM analysis_runs r WHERE r.id = ANY($1)",
        &[&run_ids],
    )? {
        counts.insert(row.get(0), (row.get(1), row.get(2), py::sum(row.get::<_, Vec<f64>>(3))));
    }
    let market_ids: Vec<i32> = requests.iter().filter_map(|request| request.market_id).collect();
    let titles: HashMap<i32, String> = s
        .query("SELECT id, title FROM markets WHERE id = ANY($1)", &[&market_ids])?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    Ok(requests
        .iter()
        .map(|request| {
            let run = finished_run(request, runs.get(&request.id));
            let saved = request.market_id.and_then(|id| titles.get(&id)).map(String::as_str);
            // Until the run has saved its market, only the screen that started it knows the title.
            let title = saved.or_else(|| request.input_payload["market_title"].as_str());
            let (reviews, journal, cost) =
                run.and_then(|run| counts.get(&run.id)).copied().unwrap_or_default();
            summary(request, title, run, reviews, journal, cost)
        })
        .collect())
}

fn summary(
    request: &AnalysisRequest,
    market_title: Option<&str>,
    run: Option<&AnalysisRun>,
    reviews: i64,
    journal: i64,
    cost: f64,
) -> Value {
    let progress = snapshot(request);
    let mut line = request.json(fields::REQUEST_SUMMARY);
    let known = json!({
        "error_message": public_failure_note(request.error_message.as_deref()),
        "market_title": market_title,
        "latest_recommendation_label": run.map(|run| run.recommendation_label),
        "latest_confidence_label": run.map(|run| run.confidence_label),
        "forecast_yes": run.and_then(|run| run.p_hat),
        "market_prior": run.and_then(|run| run.market_mid_prob),
        "review_count": reviews,
        "progress_percent": progress["percent_complete"],
        "current_stage_label": progress["current_label"],
        "current_stage_note": progress["current_note"],
        "display_summary": display_summary(request, market_title, None, run, None, &[]),
        "qualitative_label": run.and_then(|run| run.qualitative_label),
        "quality_state": run.map_or(RunQuality::Unknown, |run| run.quality_state),
        "quality_reasons": run.map_or(json!([]), |run| run.quality_reasons.clone()),
        "journal_event_count": journal,
        "estimated_cost_usd": py::round(cost, 8),
        "market_match_confidence": run.map(|run| run.market_match_json["confidence"].clone()),
    });
    line.extend(known.as_object().expect("an object").clone());
    Value::Object(line)
}

/// Old summaries can contradict the number next to them. Do not show those.
fn summary_matches_number(run: &AnalysisRun) -> bool {
    match (run.p_hat, run.qualitative_label) {
        (Some(p), Some(QualitativeLabel::LeansNo)) => p <= 0.5,
        (Some(p), Some(QualitativeLabel::LeansYes)) => p >= 0.5,
        _ => true,
    }
}

fn display_summary(
    request: &AnalysisRequest,
    market_title: Option<&str>,
    rule: Option<&RuleParse>,
    run: Option<&AnalysisRun>,
    recommendation: Option<&Recommendation>,
    factors: &[Factor],
) -> String {
    let progress = snapshot(request);
    let reason = || public_failure_note(request.error_message.as_deref()).filter(|text| !text.is_empty());
    match request.status {
        RequestStatus::Failed => {
            return match progress["current_label"].as_str() {
                Some(stage) => format!(
                    "Analysis stopped during {}. {}",
                    stage.to_lowercase(),
                    reason().as_deref().unwrap_or("Review the failure details and rerun when ready.")
                ),
                None => reason().unwrap_or_else(|| "The analysis failed before it could finish.".into()),
            };
        }
        RequestStatus::Queued => {
            return "The analysis is queued and will start building the research brief shortly.".into();
        }
        RequestStatus::Running => {
            if let Some(note) = progress["current_note"].as_str().filter(|note| !note.is_empty()) {
                return format!("Analysis in progress. {note}");
            }
        }
        RequestStatus::Complete => {}
    }
    let Some(run) = run else { return "The analysis is still assembling the research brief.".into() };
    if let Some(text) = run.final_summary.as_deref().map(str::trim).filter(|text| !text.is_empty())
        && summary_matches_number(run)
    {
        return text.to_string();
    }
    let Some(p_hat) = run.p_hat else { return "The analysis is still assembling the research brief.".into() };

    let question =
        rule.map(|rule| rule.question_text.as_str()).or(market_title).unwrap_or(&request.input_text);
    let label = recommendation.map_or(run.recommendation_label, |row| row.recommendation_label);
    let confidence = recommendation.map_or(run.confidence_label, |row| row.confidence_label);
    let decision = if p_hat > 0.5 {
        "YES is more likely"
    } else if p_hat < 0.5 {
        "NO is more likely"
    } else {
        "the market is close to a coin flip"
    };
    let mut text = format!(
        "{question}: {decision}. Current model read is YES {} / NO {}. The current posture is {} with {} confidence.",
        py::percent(Some(p_hat)),
        py::percent(Some(1.0 - p_hat)),
        label.as_str().replace('_', " "),
        confidence.as_str().replace('_', " "),
    );
    let best = |stance| factors.iter().find(|factor| factor.used_in_scoring && factor.stance == stance);
    let why = |factor: &Factor, default: &str| {
        factor.rationale.clone().filter(|text| !text.is_empty()).unwrap_or_else(|| default.into())
    };
    if let Some(factor) = best(Stance::Yes) {
        text += &format!(" Best YES case: {}", why(factor, "supportive evidence was found."));
    }
    if let Some(factor) = best(Stance::No) {
        text += &format!(" Main NO case: {}", why(factor, "contrary evidence remains visible."));
    }
    text
}

struct Available {
    rules: bool,
    sources: bool,
    social: bool,
    factors: bool,
    brief: bool,
}

/// Which parts of the report are ready to open.
fn artifact_statuses(progress: &Value, ready: &Available) -> Vec<Value> {
    let stage = |key: &str, label: &str, available: bool| {
        let stages = progress["stages"].as_array().map(Vec::as_slice).unwrap_or_default();
        let state = stages.iter().find(|stage| stage["key"] == key).unwrap_or(&Value::Null);
        json!({
            "key": key, "label": label, "status": state["status"], "note": state["note"],
            "available": available,
        })
    };
    vec![
        stage("rule_parse", "Rules interpreted", ready.rules),
        stage("retrieval", "Sources grounded", ready.sources),
        stage("social_intelligence", "Social intelligence", ready.social),
        stage("factor_mapping", "Factors scored", ready.factors),
        stage("brief_generation", "Brief written", ready.brief),
        json!({
            "key": "audit",
            "label": "Audit ready",
            "status": if ready.factors { "complete" } else { "pending" },
            "note": if ready.factors {
                "Structured scoring, uncertainty, recommendation, and grounding details are ready."
            } else {
                "The audit inspector unlocks once scored factors are ready."
            },
            "available": ready.factors,
        }),
    ]
}

fn presentation(
    request: &AnalysisRequest,
    market: Option<&Market>,
    rule: Option<&RuleParse>,
    data: Option<&RunData>,
    summary: &str,
) -> Value {
    let progress = snapshot(request);
    let run = data.map(|data| &data.run);
    let factors = data.map_or(&[][..], |data| &data.factors);
    let item = |factor: &Factor| {
        let fact = data.and_then(|data| data.facts.iter().find(|fact| fact.id == factor.fact_claim_id));
        let source =
            data.zip(fact).and_then(|(data, fact)| data.sources.iter().find(|s| s.id == fact.source_id));
        let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let weight = factor.used_in_scoring.then(|| signed_weight(factor));
        let mut notes: Vec<String> = Vec::new();
        notes.extend(source.and_then(|source| filled(&source.title).or_else(|| filled(&source.domain))));
        notes.push(factor.evidence_role.as_str().replace('_', " "));
        notes.extend(
            weight
                .map(|weight| format!("signed weight {weight:+.4}"))
                .or_else(|| filled(&factor.exclusion_reason)),
        );
        json!({
            "factor_id": factor.id,
            "source_id": source.map(|source| source.id),
            "passage_id": fact.and_then(|fact| fact.passage_id),
            "title": filled(&factor.rationale)
                .or_else(|| fact.map(|fact| fact.normalized_fact.clone()))
                .unwrap_or_else(|| "Evidence item".into()),
            "note": notes.join(" · "),
            "evidence_role": factor.evidence_role,
            "source_title": source.and_then(|source| source.title.as_ref()),
            "signed_weight": weight,
        })
    };
    let scored = |stance| -> Vec<Value> {
        factors.iter().filter(|f| f.used_in_scoring && f.stance == stance).take(4).map(item).collect()
    };
    let context: Vec<Value> = factors.iter().filter(|f| !f.used_in_scoring).take(6).map(item).collect();

    let confidence = run.map(|run| run.confidence_label.as_str().replace('_', " ").to_lowercase());
    let confidence = confidence.unwrap_or_default();
    let thesis = match request.status {
        RequestStatus::Failed => match progress["current_label"].as_str() {
            Some(stage) => format!("Analysis stopped during {}.", stage.to_lowercase()),
            None => "Analysis stopped before the memo could finish.".into(),
        },
        RequestStatus::Queued | RequestStatus::Running => {
            "The memo is still assembling. Partial artifacts will unlock as each stage finishes.".into()
        }
        RequestStatus::Complete => match run.map(|run| (run.p_hat, run.qualitative_label)) {
            Some((Some(p_hat), _)) => format!(
                "Current read: YES {} / NO {} with {confidence} confidence.",
                py::percent(Some(p_hat)),
                py::percent(Some(1.0 - p_hat))
            ),
            Some((None, Some(label))) => {
                format!("Current read: {} with {confidence} confidence.", label.as_str().replace('_', " "))
            }
            _ => summary.to_string(),
        },
    };
    let status_note = request
        .error_message
        .as_deref()
        .filter(|text| !text.is_empty())
        .map(|text| public_failure_note(Some(text)).unwrap_or_default())
        .or_else(|| progress["current_note"].as_str().filter(|note| !note.is_empty()).map(str::to_string))
        .or_else(|| run?.numeric_estimate_reason.clone().filter(|reason| !reason.is_empty()));
    let caveats = run.and_then(|run| run.why_wrong_summary.as_deref()).filter(|text| !text.is_empty()).unwrap_or(
        "The read can still change as new official information, clearer resolution language, or stronger contradictory evidence arrives.",
    );
    json!({
        "headline": market.map_or(&request.input_text, |market| &market.title),
        "thesis": thesis,
        "status_note": status_note,
        "brief_sections": {
            "what_it_means": summary,
            "why_yes": scored(Stance::Yes),
            "why_no": scored(Stance::No),
            "context": context,
            "caveats": caveats,
        },
        "artifact_statuses": artifact_statuses(&progress, &available(rule, data)),
    })
}

fn available(rule: Option<&RuleParse>, data: Option<&RunData>) -> Available {
    Available {
        rules: rule.is_some(),
        sources: data.is_some_and(|data| !data.sources.is_empty()),
        social: data.is_some_and(|data| data.social.is_some()),
        factors: data.is_some_and(|data| !data.factors.is_empty()),
        brief: data
            .is_some_and(|data| data.run.final_summary.as_deref().is_some_and(|text| !text.is_empty())),
    }
}

fn list<T>(rows: Option<&Vec<T>>, json: impl Fn(&T) -> Map<String, Value>) -> Vec<Value> {
    rows.into_iter().flatten().map(|row| Value::Object(json(row))).collect()
}

/// The full report.
pub fn detail(s: &mut Session, request: &AnalysisRequest) -> Result<Value> {
    let rule = current_rule_parse(s, request)?;
    let runs = current_runs(s, std::slice::from_ref(request))?;
    let line = summaries(s, std::slice::from_ref(request), &runs)?.remove(0);
    let data = runs.into_values().next().map(|run| RunData::load(s, run)).transpose()?;
    let data = data.as_ref();
    let market = request.market_id.map(|id| Market::find(s, id)).transpose()?.flatten();
    let run_market = match data.and_then(|data| data.run.market_id) {
        Some(id) if Some(id) == request.market_id => market.clone(),
        Some(id) => Market::find(s, id)?,
        None => None,
    };

    let trusted: Vec<Value> = data
        .into_iter()
        .flat_map(|data| &data.sources)
        .filter(|source| source.source_kind == SourceKind::LiveSocial)
        .filter(|source| social_trust::metadata_is_trusted(source.source_tier, &source.metadata_json))
        .map(|source| Value::Object(source.json(fields::SOURCE)))
        .collect();
    let recommendation = data.and_then(|data| data.recommendation.as_ref());
    let recommendation_json = recommendation.map(|row| row.json(fields::RECOMMENDATION));
    let text = display_summary(
        request,
        market.as_ref().map(|market| market.title.as_str()),
        rule.as_ref(),
        data.map(|data| &data.run),
        recommendation,
        data.map_or(&[], |data| &data.factors),
    );
    let audit = rule
        .as_ref()
        .zip(data.filter(|data| !data.factors.is_empty()))
        .map(|(rule, data)| audit::build(rule, data, run_market.as_ref()));
    let mut passages: Vec<&Passage> = data.into_iter().flat_map(|data| &data.passages).collect();
    passages.sort_by(|a, b| {
        a.source_id
            .cmp(&b.source_id)
            .then(b.relevance_score.total_cmp(&a.relevance_score))
            .then(a.passage_index.cmp(&b.passage_index))
    });
    let passages: Vec<_> = passages.into_iter().map(|row| Value::Object(row.json(fields::PASSAGE))).collect();
    let run = data.map(|data| {
        let mut run = data.run.json(fields::ANALYSIS_RUN);
        run.insert("recommendation".into(), json!(recommendation_json));
        run
    });
    let social = data.and_then(|data| data.social.as_ref()).map(|row| {
        let mut social = row.json(fields::SOCIAL_INTEL_SUMMARY);
        social.insert("trusted_accounts_count".into(), trusted.len().into());
        social
    });
    Ok(json!({
        "request": line,
        "market": market.as_ref().map(|market| market.json(fields::MARKET)),
        "latest_rule_parse": rule.as_ref().map(|rule| rule.json(fields::RULE_PARSE)),
        "latest_run": run,
        "recommendation": recommendation_json,
        "progress": snapshot(request),
        "audit": audit,
        "presentation": presentation(request, market.as_ref(), rule.as_ref(), data, &text),
        "display_summary": text,
        "last_updated_at": py::json_time(request.updated_at),
        "social_intel_summary": social,
        "sources": list(data.map(|data| &data.sources), |row| row.json(fields::SOURCE)),
        "documents": list(data.map(|data| &data.documents), |row| row.json(fields::DOCUMENT)),
        "passages": passages,
        "trusted_social_sources": trusted,
        "fact_claims": list(data.map(|data| &data.facts), |row| row.json(fields::FACT_CLAIM)),
        "factors": list(data.map(|data| &data.factors), |row| row.json(fields::FACTOR)),
        "reviews": list(data.map(|data| &data.reviews), |row| row.json(fields::REVIEW)),
    }))
}

/// What the report asks for every few seconds while an analysis runs.
pub fn progress(s: &mut Session, request: &AnalysisRequest) -> Result<Value> {
    let rule = current_rule_parse(s, request)?;
    let runs = current_runs(s, std::slice::from_ref(request))?;
    let line = summaries(s, std::slice::from_ref(request), &runs)?.remove(0);
    let data = runs.into_values().next().map(|run| RunData::load(s, run)).transpose()?;
    let progress = progress::snapshot(request);
    Ok(json!({
        "request": line,
        "presentation": {
            "artifact_statuses": artifact_statuses(&progress, &available(rule.as_ref(), data.as_ref())),
        },
        "progress": progress,
        "last_updated_at": py::json_time(request.updated_at),
    }))
}

pub fn ledger(s: &mut Session, request: &AnalysisRequest) -> Result<Value> {
    let run = current_run(s, request)?;
    let events = match (&run, request.started_at) {
        (Some(run), _) => {
            ExecutionEvent::select(s, "WHERE analysis_run_id = $1 ORDER BY created_at, id", &[&run.id])?
        }
        (None, Some(start)) => ExecutionEvent::select(
            s,
            "WHERE request_id = $1 AND analysis_run_id IS NULL AND created_at >= $2 ORDER BY created_at, id",
            &[&request.id, &start],
        )?,
        (None, None) => Vec::new(),
    };
    let (stages, calls): (Vec<_>, Vec<_>) = events.into_iter().partition(|event| event.event_kind == "stage");
    let cost = py::sum(calls.iter().map(|event| event.estimated_cost_usd));
    let json = |events: &Vec<ExecutionEvent>| list(Some(events), |event| event.json(fields::EXECUTION_EVENT));
    Ok(json!({
        "stages": json(&stages),
        "calls": json(&calls),
        "run_quality": run.as_ref().map_or(RunQuality::Unknown, |run| run.quality_state),
        "quality_reasons": run.as_ref().map_or(json!([]), |run| run.quality_reasons.clone()),
        "totals": {
            "calls": calls.iter().filter(|event| event.event_kind == "model_call").count(),
            "cache_hits": calls.iter().filter(|event| event.cache_hit).count(),
            "tokens": calls.iter().map(|e| i64::from(e.prompt_tokens + e.completion_tokens)).sum::<i64>(),
            "estimated_cost_usd": py::round(cost, 8),
        },
    }))
}
