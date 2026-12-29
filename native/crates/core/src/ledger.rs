//! The run ledger: what each step did, what it cost, and the limits that stop a run.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::db::lock;
use crate::enums::{ExecutionResultMode, RunQuality};
use crate::rows::{AnalysisRequest, ExecutionEvent};
use crate::{Error, Result, Session, Settings, py};

/// The analysis that ledger rows belong to. Without a request, nothing is recorded.
pub struct RunContext {
    pub request_id: Option<i32>,
    run_id: Mutex<Option<i32>>,
    pub settings: Arc<Settings>,
}

impl RunContext {
    pub fn new(request_id: Option<i32>, settings: Arc<Settings>) -> Self {
        Self { request_id, run_id: Mutex::new(None), settings }
    }

    pub fn run_id(&self) -> Option<i32> {
        *lock(&self.run_id)
    }
}

pub fn stage_for_task(task: &str) -> &str {
    match task {
        "fact_extract" => "fact_extraction",
        "fact_verify" => "fact_verification",
        "evidence_role" => "evidence_classification",
        "evidence_adjudication" => "factor_mapping",
        "blind_probability" => "probability_estimation",
        "final_brief" => "brief_generation",
        "fred" => "retrieval",
        other => other,
    }
}

/// A ledger row to write. Start from `Event::new` and set what applies.
pub struct Event<'a> {
    pub stage_key: &'a str,
    pub event_kind: &'a str,
    pub result_mode: ExecutionResultMode,
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub task_name: Option<&'a str>,
    pub prompt_version: Option<&'a str>,
    pub cache_hit: bool,
    pub latency_ms: i32,
    pub prompt_tokens: i32,
    pub completion_tokens: i32,
    pub estimated_cost_usd: f64,
    pub error_class: Option<&'a str>,
    pub detail: Value,
}

impl<'a> Event<'a> {
    pub fn new(stage_key: &'a str, event_kind: &'a str, result_mode: ExecutionResultMode) -> Self {
        Self {
            stage_key,
            event_kind,
            result_mode,
            provider: None,
            model: None,
            task_name: None,
            prompt_version: None,
            cache_hit: false,
            latency_ms: 0,
            prompt_tokens: 0,
            completion_tokens: 0,
            estimated_cost_usd: 0.0,
            error_class: None,
            detail: json!({}),
        }
    }
}

pub fn record(s: &mut Session, ctx: &RunContext, event: Event) -> Result<()> {
    let Some(request_id) = ctx.request_id else { return Ok(()) };
    let text = |value: Option<&str>| value.map(str::to_string);
    ExecutionEvent {
        id: 0,
        request_id,
        analysis_run_id: ctx.run_id(),
        stage_key: event.stage_key.into(),
        event_kind: event.event_kind.into(),
        provider: text(event.provider),
        model: text(event.model),
        task_name: text(event.task_name),
        prompt_version: text(event.prompt_version),
        result_mode: event.result_mode,
        cache_hit: event.cache_hit,
        attempt_count: 1,
        latency_ms: event.latency_ms.max(0),
        prompt_tokens: event.prompt_tokens.max(0),
        completion_tokens: event.completion_tokens.max(0),
        estimated_cost_usd: event.estimated_cost_usd.max(0.0),
        error_class: text(event.error_class),
        detail_json: event.detail,
        created_at: py::now(),
    }
    .insert(s)
}

/// Stop before the next paid call when the run has used up one of its limits.
pub fn enforce_budget(s: &mut Session, ctx: &RunContext, task: &str) -> Result<()> {
    let Some(request_id) = ctx.request_id else { return Ok(()) };
    let started_at = AnalysisRequest::find(s, request_id)?.and_then(|request| request.started_at);
    let row = s.query_one(
        "SELECT count(id), coalesce(sum(prompt_tokens + completion_tokens), 0)::bigint, \
         coalesce(sum(estimated_cost_usd), 0.0)::float8 FROM execution_events \
         WHERE request_id = $1 AND event_kind = 'model_call' AND NOT cache_hit \
         AND ($2::timestamptz IS NULL OR created_at >= $2)",
        &[&request_id, &started_at],
    )?;
    let (calls, tokens, cost): (i64, i64, f64) = (row.get(0), row.get(1), row.get(2));
    let elapsed = started_at.map_or(0.0, |start| seconds(py::now() - start));
    let limits = &ctx.settings;
    let reason = if calls >= limits.max_run_calls {
        "call_limit"
    } else if tokens >= limits.max_run_tokens {
        "token_limit"
    } else if cost >= limits.max_run_cost_usd {
        "cost_limit"
    } else if elapsed >= limits.max_run_wall_seconds as f64 {
        "wall_time_limit"
    } else {
        return Ok(());
    };
    record(
        s,
        ctx,
        Event {
            task_name: Some(task),
            error_class: Some("RunBudgetExceeded"),
            detail: json!({
                "reason": reason,
                "calls": calls,
                "tokens": tokens,
                "cost_usd": cost,
                "elapsed_seconds": py::round(elapsed, 3),
            }),
            ..Event::new(stage_for_task(task), "budget_exceeded", ExecutionResultMode::Failed)
        },
    )?;
    Err(Error::Budget(format!("Run budget exceeded: {reason}")))
}

fn seconds(span: chrono::TimeDelta) -> f64 {
    span.num_microseconds().unwrap_or_default() as f64 / 1e6
}

/// Attach the calls made before the run existed, such as the rule parse.
pub fn bind_run(s: &mut Session, ctx: &RunContext, run_id: i32) -> Result<()> {
    *lock(&ctx.run_id) = Some(run_id);
    let Some(request_id) = ctx.request_id else { return Ok(()) };
    s.execute(
        "UPDATE execution_events e SET analysis_run_id = $1 FROM analysis_requests r \
         WHERE r.id = $2 AND e.request_id = r.id AND e.analysis_run_id IS NULL \
         AND (r.started_at IS NULL OR e.created_at >= r.started_at)",
        &[&run_id, &request_id],
    )?;
    Ok(())
}

/// Tokens in and out, from either provider's usage fields.
pub fn usage_counts(response: &Value) -> (i32, i32) {
    let usage = &response["usage"];
    let count = |first: &str, second: &str| {
        let value = usage.get(first).or_else(|| usage.get(second)).unwrap_or(&Value::Null);
        value.as_f64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(0.0) as i32
    };
    (count("prompt_tokens", "input_tokens"), count("completion_tokens", "output_tokens"))
}

/// Estimate what a call cost. A charge the provider reports takes priority.
pub fn estimate_cost(
    settings: &Settings,
    provider: &str,
    prompt_tokens: i32,
    completion_tokens: i32,
    response: &Value,
) -> f64 {
    let usage = &response["usage"];
    let (input_rate, cached_rate, output_rate) = match provider {
        "xai" => {
            let ticks = &usage["cost_in_usd_ticks"];
            let ticks = ticks
                .as_u64()
                .or_else(|| ticks.as_str().filter(|t| t.bytes().all(|b| b.is_ascii_digit()))?.parse().ok());
            if let Some(ticks) = ticks {
                return ticks as f64 / 10_000_000_000.0;
            }
            // Grok 4.7 rates, for a reply without a reported charge.
            if prompt_tokens >= 200_000 { (4.0, 1.0, 12.0) } else { (2.0, 0.5, 6.0) }
        }
        "openai" => (
            settings.openai_input_usd_per_million,
            settings.openai_cached_usd_per_million,
            settings.openai_output_usd_per_million,
        ),
        _ => return 0.0,
    };
    let filled = |name: &str| usage.get(name).filter(|v| v.as_object().is_some_and(|o| !o.is_empty()));
    let cached = filled("prompt_tokens_details")
        .or_else(|| filled("input_tokens_details"))
        .and_then(|details| details["cached_tokens"].as_i64())
        .map_or(0, |cached| cached.min(prompt_tokens.into()).max(0));
    let cost = (i64::from(prompt_tokens) - cached) as f64 * input_rate + cached as f64 * cached_rate;
    py::round((cost + f64::from(completion_tokens) * output_rate) / 1_000_000.0, 10)
}

pub struct ModelCallRecord<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub task_name: &'a str,
    pub prompt_version: &'a str,
    pub result_mode: ExecutionResultMode,
    pub elapsed: Duration,
    pub cache_hit: bool,
    pub response: Option<&'a Value>,
    pub error: Option<&'a Error>,
    pub detail: Value,
}

pub fn record_model_call(s: &mut Session, ctx: &RunContext, call: ModelCallRecord) -> Result<()> {
    let response = call.response.unwrap_or(&Value::Null);
    let (prompt_tokens, completion_tokens) = usage_counts(response);
    record(
        s,
        ctx,
        Event {
            provider: Some(call.provider),
            model: Some(call.model),
            task_name: Some(call.task_name),
            prompt_version: Some(call.prompt_version),
            cache_hit: call.cache_hit,
            latency_ms: (call.elapsed.as_millis() as i32).max(1),
            prompt_tokens,
            completion_tokens,
            estimated_cost_usd: if call.cache_hit {
                0.0
            } else {
                estimate_cost(&ctx.settings, call.provider, prompt_tokens, completion_tokens, response)
            },
            error_class: call.error.map(Error::class),
            detail: call.detail,
            ..Event::new(stage_for_task(call.task_name), "model_call", call.result_mode)
        },
    )
}

/// Record that fixed rules replaced a model. A run at its limit stops here instead.
pub fn record_fallback(
    s: &mut Session,
    ctx: &RunContext,
    task: &str,
    provider: &str,
    model: Option<&str>,
    error: Option<Error>,
) -> Result<()> {
    if let Some(Error::Budget(_)) = error {
        return Err(error.expect("just matched"));
    }
    record(
        s,
        ctx,
        Event {
            provider: Some(provider),
            model,
            task_name: Some(task),
            prompt_version: Some(&format!("{task}_v1")),
            latency_ms: 1,
            error_class: Some(error.as_ref().map_or("ProviderNotConfigured", Error::class)),
            ..Event::new(stage_for_task(task), "fallback", ExecutionResultMode::DeterministicFallback)
        },
    )
}

/// Add one ledger row per stage, from the progress the run saved.
pub fn finalize_stages(
    s: &mut Session,
    ctx: &RunContext,
    request: &AnalysisRequest,
    run_id: i32,
) -> Result<()> {
    let existing: Vec<String> = s
        .query(
            "SELECT stage_key FROM execution_events WHERE analysis_run_id = $1 AND event_kind = 'stage'",
            &[&run_id],
        )?
        .iter()
        .map(|row| row.get(0))
        .collect();
    let empty = Map::new();
    for (stage, state) in request.progress_json["stages"].as_object().unwrap_or(&empty) {
        if existing.contains(stage) {
            continue;
        }
        let mode = match state["status"].as_str() {
            Some("skipped") => ExecutionResultMode::Skipped,
            Some("failed") => ExecutionResultMode::Failed,
            _ => ExecutionResultMode::Model,
        };
        record(
            s,
            ctx,
            Event {
                latency_ms: stage_latency_ms(state),
                detail: json!({"status": state["status"], "note": state["note"]}),
                ..Event::new(stage, "stage", mode)
            },
        )?;
    }
    Ok(())
}

fn stage_latency_ms(state: &Value) -> i32 {
    let time = |name: &str| state[name].as_str().and_then(py::parse_time);
    match (time("started_at"), time("completed_at")) {
        (Some(start), Some(end)) => ((end - start).num_milliseconds() as i32).max(1),
        _ => 1,
    }
}

/// Recorded like every other call, but never part of run quality, because the forecast
/// does not use them.
const AUXILIARY_TASKS: &[&str] = &["blind_probability"];

pub fn derive_quality(events: &[ExecutionEvent], has_directional_evidence: bool) -> (RunQuality, Vec<Value>) {
    if events.is_empty() {
        return (RunQuality::Unknown, vec![json!({"code": "missing_execution_ledger"})]);
    }
    let tasks = |mode: ExecutionResultMode, use_stage: bool| -> Vec<&str> {
        let mut names: Vec<_> = events
            .iter()
            .filter(|event| event.result_mode == mode)
            .filter_map(|event| {
                let task = event.task_name.as_deref().filter(|name| !name.is_empty());
                if task.is_some_and(|name| AUXILIARY_TASKS.contains(&name)) {
                    return None;
                }
                task.or(use_stage.then_some(event.stage_key.as_str()))
            })
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    };
    let mut reasons = Vec::new();
    let fallbacks = tasks(ExecutionResultMode::DeterministicFallback, false);
    if !fallbacks.is_empty() {
        reasons.push(json!({"code": "deterministic_fallback", "tasks": fallbacks}));
    }
    let failed = tasks(ExecutionResultMode::Failed, true);
    if !failed.is_empty() {
        reasons.push(json!({"code": "failed_execution", "tasks": failed}));
    }
    if !has_directional_evidence {
        reasons.push(json!({"code": "zero_qualifying_directional_evidence"}));
    }
    (if reasons.is_empty() { RunQuality::Clean } else { RunQuality::Warning }, reasons)
}
