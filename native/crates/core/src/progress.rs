//! The stages of an analysis, and the progress the app shows while it runs.

use serde_json::{Map, Value, json};

use crate::enums::RequestStatus;
use crate::py;
use crate::rows::AnalysisRequest;

pub struct Stage {
    pub key: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub optional: bool,
}

const fn stage(key: &'static str, label: &'static str, description: &'static str, optional: bool) -> Stage {
    Stage { key, label, description, optional }
}

pub const STAGES: &[Stage] = &[
    stage("normalize", "Normalize Input", "Prepare the request and determine what needs to run.", false),
    stage("market_lookup", "Market Lookup", "Resolve Polymarket metadata and current market context.", true),
    stage(
        "rule_parse",
        "Rule Parse",
        "Interpret the question, deadline, template, and resolution logic.",
        false,
    ),
    stage("retrieval", "Retrieval", "Gather official, news, and supporting sources.", false),
    stage(
        "social_intelligence",
        "Social Intelligence",
        "Read live X intelligence for trusted accounts and broader consensus.",
        true,
    ),
    stage(
        "fact_extraction",
        "Fact Extraction",
        "Extract structured claims from the gathered material.",
        false,
    ),
    stage(
        "fact_verification",
        "Fact Verification",
        "Check extracted claims against source context before scoring.",
        false,
    ),
    stage(
        "evidence_classification",
        "Evidence Classification",
        "Classify each verified claim by its role relative to the YES and NO conditions.",
        false,
    ),
    stage(
        "factor_mapping",
        "Factor Mapping",
        "Translate verified claims into directional factors and weights.",
        false,
    ),
    stage(
        "probability_estimation",
        "Probability Estimation",
        "Apply evidence, uncertainty, and market context to the probability model.",
        false,
    ),
    stage(
        "brief_generation",
        "Brief Generation",
        "Assemble the final memo, caveats, and recommendation language.",
        false,
    ),
    stage("complete", "Complete", "The analysis has finished and the brief is ready to inspect.", false),
];

pub fn stage_by_key(key: &str) -> Option<&'static Stage> {
    STAGES.iter().find(|stage| stage.key == key)
}

fn blank_stage() -> Value {
    json!({"status": "pending", "note": null, "started_at": null, "completed_at": null})
}

pub fn initial() -> Value {
    let stages: Map<_, _> = STAGES.iter().map(|s| (s.key.to_string(), blank_stage())).collect();
    json!({"version": 1, "last_updated_at": py::isoformat(py::now()), "stages": stages})
}

/// The saved progress with every missing part filled in. Old requests may lack stages.
fn filled(saved: &Value) -> Value {
    let mut progress = saved.clone();
    if !progress.is_object() {
        progress = json!({});
    }
    let defaults = initial();
    for key in ["version", "stages", "last_updated_at"] {
        if progress.get(key).is_none() {
            progress[key] = defaults[key].clone();
        }
    }
    for stage in STAGES {
        let state = &mut progress["stages"][stage.key];
        if state.is_null() {
            *state = json!({});
        }
        for (key, value) in blank_stage().as_object().expect("an object") {
            if state.get(key).is_none() {
                state[key] = value.clone();
            }
        }
    }
    progress
}

fn mark(request: &mut AnalysisRequest, key: &str, status: &str, note: &str) {
    assert!(stage_by_key(key).is_some(), "unknown analysis stage: {key}");
    let mut progress = filled(&request.progress_json);
    let now = Value::from(py::isoformat(py::now()));
    let state = &mut progress["stages"][key];
    if state["started_at"].as_str().is_none_or(str::is_empty) {
        state["started_at"] = now.clone();
    }
    if status != "running" {
        state["completed_at"] = now.clone();
    }
    state["status"] = status.into();
    state["note"] = note.into();
    progress["last_updated_at"] = now;
    request.progress_json = progress;
    if matches!(status, "running" | "failed") || (key == "complete" && status == "complete") {
        request.current_stage = Some(key.into());
    }
}

/// The columns the functions below change. Pass them to `AnalysisRequest::update`.
pub const CHANGED: &[&str] = &["progress_json", "current_stage"];

pub fn running(request: &mut AnalysisRequest, key: &str, note: &str) {
    mark(request, key, "running", note);
}

pub fn complete(request: &mut AnalysisRequest, key: &str, note: &str) {
    mark(request, key, "complete", note);
}

pub fn skipped(request: &mut AnalysisRequest, key: &str, note: &str) {
    mark(request, key, "skipped", note);
}

pub fn failed(request: &mut AnalysisRequest, key: &str, note: &str) {
    mark(request, key, "failed", note);
}

pub const INTERNAL_ERROR: &str =
    "An internal error stopped the analysis. Check the log and the provider settings.";

/// Old requests may contain a raw error, including SQL parameters. Never show those.
pub fn public_failure_note(note: Option<&str>) -> Option<String> {
    const PRIVATE: &[&str] = &[
        "psycopg",
        "sqlalchemy",
        "[sql:",
        "[parameters:",
        "traceback",
        "api_key",
        "bearer ",
        "authorization",
        "https://",
        "http://",
        "sk-",
        "tvly-",
        "xai-",
    ];
    let note = note?;
    let lowered = note.to_lowercase();
    let text = if lowered.contains("undefinedcolumn") || lowered.contains("no such column") {
        "A database column was missing when this analysis ran."
    } else if PRIVATE.iter().any(|marker| lowered.contains(marker)) {
        INTERNAL_ERROR
    } else {
        note
    };
    Some(text.to_string())
}

/// Progress in the form of an API answer.
pub fn snapshot(request: &AnalysisRequest) -> Value {
    let progress = filled(&request.progress_json);
    let states = &progress["stages"];
    let stages: Vec<Value> = STAGES
        .iter()
        .map(|stage| {
            let state = &states[stage.key];
            let note = if state["status"] == "failed" {
                public_failure_note(state["note"].as_str()).into()
            } else {
                state["note"].clone()
            };
            json!({
                "key": stage.key,
                "label": stage.label,
                "description": stage.description,
                "optional": stage.optional,
                "status": state["status"],
                "note": note,
                "started_at": api_time(&state["started_at"]),
                "completed_at": api_time(&state["completed_at"]),
            })
        })
        .collect();

    let total = STAGES.len() - 1;
    let finished = STAGES[..total]
        .iter()
        .filter(|stage| matches!(states[stage.key]["status"].as_str(), Some("complete" | "skipped")))
        .count();

    let mut current_stage = request.current_stage.clone();
    let mut label = None;
    let mut note;
    let mut percent = 0;
    if request.status == RequestStatus::Queued {
        current_stage = Some("queued".into());
        label = Some("Queued");
        note = Some("Waiting for the worker to start the analysis.".to_string());
    } else {
        match current_stage.as_deref().and_then(stage_by_key) {
            Some(stage) => {
                label = Some(stage.label);
                note = states[stage.key]["note"].as_str().map(str::to_string);
            }
            None => note = request.error_message.clone(),
        }
        percent = if request.status == RequestStatus::Complete {
            100
        } else {
            py::round(finished as f64 / total as f64 * 100.0, 0) as i64
        };
    }
    if request.status == RequestStatus::Failed {
        let reason = request.error_message.as_deref().filter(|text| !text.is_empty());
        note = public_failure_note(reason.or(note.as_deref()));
    }
    json!({
        "current_stage": current_stage,
        "current_label": label,
        "current_note": note,
        "completed_count": finished,
        "total_count": total,
        "percent_complete": percent,
        "stages": stages,
        "last_updated_at": api_time(&progress["last_updated_at"]),
    })
}

fn api_time(saved: &Value) -> Value {
    saved.as_str().and_then(py::parse_time).map(py::json_time).into()
}
