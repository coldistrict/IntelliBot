use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ib_core::enums::*;
use ib_core::params::Params;
use ib_core::rows::{AnalysisRequest, AnalysisRun, RuleParse};
use ib_core::testing::{TestDb, settings};
use ib_core::{Error, progress, py};
use serde_json::{Value, json};

use crate::Engine;
use crate::analyses::Analyses;
use crate::dispatch::{Dispatcher, Work};

mod backups;
mod saved_answers;

/// The engine's analysis part, with a worker that does `work` instead of research.
fn analyses(db: &TestDb, work: impl Fn(i32) + Send + Sync + 'static) -> Analyses {
    let work: Work = Arc::new(work);
    Analyses { database: db.database.clone(), dispatcher: Dispatcher::new(db.database.clone(), work) }
}

fn ask(analyses: &Analyses, method: &str, params: Value) -> Result<Value, (u16, String)> {
    analyses.call(method, &Params(&params)).expect("a known method").map_err(|error| match error {
        Error::Api { status, detail } => (status, detail),
        error => (500, error.to_string()),
    })
}

fn status(analyses: &Analyses, method: &str, params: Value) -> u16 {
    ask(analyses, method, params).map_or_else(|(status, _)| status, |_| 200)
}

fn add_request(db: &TestDb, text: &str, status: RequestStatus) -> AnalysisRequest {
    let now = py::now();
    let mut request = AnalysisRequest {
        id: 0,
        mode: Mode::Manual,
        input_type: InputType::CustomClaim,
        input_text: text.into(),
        input_payload: json!({}),
        progress_json: progress::initial(),
        market_id: None,
        template_requested: None,
        template_selected: Some(TemplateKey::MacroPolicy),
        status,
        current_stage: Some("retrieval".into()),
        error_message: None,
        started_at: Some(now),
        completed_at: None,
        created_at: now,
        updated_at: now,
    };
    let mut s = db.database.session().unwrap();
    request.insert(&mut s).unwrap();
    s.commit().unwrap();
    request
}

/// A finished attempt with a forecast, as the pipeline leaves it.
fn add_run(db: &TestDb, request: &AnalysisRequest) {
    let now = py::now();
    let mut s = db.database.session().unwrap();
    let mut rules = RuleParse {
        id: 0,
        analysis_request_id: request.id,
        market_id: None,
        question_text: request.input_text.clone(),
        event: "A cut".into(),
        entity_names: json!([]),
        action: "cut".into(),
        claim_family: ClaimFamily::MacroPolicy,
        yes_condition: "A cut".into(),
        no_condition: "No cut".into(),
        deadline_text: None,
        deadline_utc: None,
        timezone_text: None,
        resolution_definition: None,
        directional_scoring_policy: json!({}),
        official_resolution_source: None,
        fallback_sources: json!([]),
        official_domains: json!([]),
        ambiguity_flags: json!([]),
        clarity_score: 0.8,
        resolution_risk: 0.2,
        suitable_for_auto: false,
        deadline_provenance: json!({}),
        template_detected: TemplateKey::MacroPolicy,
        created_at: now,
    };
    rules.insert(&mut s).unwrap();
    let mut run = AnalysisRun {
        id: 0,
        request_id: request.id,
        market_id: None,
        rule_parse_id: rules.id,
        template_selected: TemplateKey::MacroPolicy,
        market_mid_prob: None,
        yes_exec_price: None,
        no_exec_price: None,
        priced_in_risk_label: None,
        numeric_estimate_available: true,
        numeric_estimate_reason: None,
        qualitative_label: None,
        p_hat: Some(0.6),
        p_low: Some(0.5),
        p_high: Some(0.7),
        confidence_label: ConfidenceLabel::Medium,
        recommendation_label: RecommendationLabel::AnalysisOnly,
        why_wrong_summary: None,
        final_summary: Some("A cut is likely.".into()),
        quality_state: RunQuality::Clean,
        quality_reasons: json!([]),
        attempt_reason: AttemptReason::Original,
        market_match_json: json!({}),
        evidence_update: None,
        blind_p_hat: None,
        created_at: now,
    };
    run.insert(&mut s).unwrap();
    s.execute(
        "INSERT INTO published_forecasts (analysis_run_id, request_id, published_at, model_version, \
         prompt_versions_json, market_snapshot_json, quality_state, attempt_reason, is_repeat) \
         VALUES ($1, $2, now(), 'test', '{}', '{}', 'clean', 'original', false)",
        &[&run.id, &request.id],
    )
    .unwrap();
    s.commit().unwrap();
}

#[test]
fn unfinished_work_is_queued_again_and_run() {
    let db = TestDb::new();
    let queued = add_request(&db, "First?", RequestStatus::Queued).id;
    let running = add_request(&db, "Second?", RequestStatus::Running).id;
    add_request(&db, "Done?", RequestStatus::Complete);
    let (sent, received) = channel();
    let sent = Mutex::new(sent);
    let analyses = analyses(&db, move |id| sent.lock().unwrap().send(id).unwrap());

    assert_eq!(analyses.dispatcher.resume_unfinished().unwrap(), [queued, running]);

    let mut ran: Vec<_> =
        (0..2).map(|_| received.recv_timeout(Duration::from_secs(5)).expect("a started run")).collect();
    ran.sort();
    assert_eq!(ran, [queued, running]);
    let request = AnalysisRequest::find(&mut db.database.session().unwrap(), running).unwrap().unwrap();
    assert_eq!(request.status, RequestStatus::Queued);
    assert_eq!(request.current_stage.as_deref(), Some("queued"));
    assert_eq!(request.started_at, None);
}

#[test]
fn a_running_analysis_cannot_start_twice_and_a_crash_marks_it_failed() {
    let db = TestDb::new();
    let request = add_request(&db, "Will it crash?", RequestStatus::Complete);
    let (release, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let analyses = analyses(&db, move |_| {
        let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(5));
        panic!("unexpected");
    });

    let answer = ask(&analyses, "analyses.rerun", json!({"id": request.id})).unwrap();
    assert_eq!(answer["request"]["status"], "queued");
    assert!(!analyses.dispatcher.reserve(request.id));
    assert_eq!(status(&analyses, "analyses.rerun", json!({"id": request.id})), 409);
    assert_eq!(ask(&analyses, "analyses.active_count", json!({})).unwrap()["count"], 1);

    release.send(()).unwrap();
    for _ in 0..100 {
        if analyses.dispatcher.reserve(request.id) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let detail = ask(&analyses, "analyses.get", json!({"id": request.id})).unwrap();
    assert_eq!(detail["request"]["status"], "failed");
    assert!(detail["request"]["error_message"].as_str().unwrap().contains("internal error"));
}

#[test]
fn a_new_analysis_is_saved_with_its_choices() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| {});
    let created = ask(
        &analyses,
        "analyses.create",
        json!({"custom_claim": "  Will the Fed cut by June 2027?  ", "skip_market_lookup": true,
               "template_requested": "macro_policy", "include_live_x_intelligence": false}),
    )
    .unwrap();
    assert_eq!(created["request"]["status"], "queued");
    assert_eq!(created["request"]["input_text"], "Will the Fed cut by June 2027?");

    let id = created["request"]["id"].as_i64().unwrap() as i32;
    let saved = AnalysisRequest::find(&mut db.database.session().unwrap(), id).unwrap().unwrap();
    assert_eq!(saved.input_type, InputType::CustomClaim);
    assert_eq!(saved.template_requested, Some(TemplateKey::MacroPolicy));
    assert_eq!(saved.input_payload["skip_market_lookup"], true);
    assert_eq!(saved.input_payload["include_live_x_intelligence"], false);
}

#[test]
fn a_new_analysis_shows_the_question_before_its_market_is_saved() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| {});
    let titles = |id: &Value| {
        let one = json!({"id": id});
        let list = ask(&analyses, "analyses.list", json!({})).unwrap();
        let item = list["items"].as_array().unwrap().iter().find(|item| item["id"] == *id).unwrap().clone();
        let detail = ask(&analyses, "analyses.get", one.clone()).unwrap()["request"].clone();
        let progress = ask(&analyses, "analyses.progress", one).unwrap()["request"].clone();
        [item, detail, progress].map(|line| line["market_title"].clone())
    };
    let create = |input| ask(&analyses, "analyses.create", input).unwrap()["request"].clone();

    let request = create(json!({"polymarket_market_id": "7745901", "market_title": " Will it rain? "}));
    assert_eq!(request["market_title"], "Will it rain?");
    assert_eq!(request["market_id"], Value::Null);
    assert_eq!(titles(&request["id"]), ["Will it rain?"; 3]);
    let typed = create(json!({"polymarket_market_id": "7745902"}));
    assert_eq!(titles(&typed["id"]), [Value::Null, Value::Null, Value::Null]);

    // The saved market knows better.
    let mut s = db.database.session().unwrap();
    s.execute(
        "WITH market AS (INSERT INTO markets (polymarket_id, title, created_at, updated_at) \
         VALUES ('7745901', 'Will it rain in May?', now(), now()) RETURNING id) \
         UPDATE analysis_requests SET market_id = market.id FROM market WHERE input_text = '7745901'",
        &[],
    )
    .unwrap();
    s.commit().unwrap();
    assert_eq!(titles(&request["id"]), ["Will it rain in May?"; 3]);
}

#[test]
fn an_unusable_question_starts_nothing() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| panic!("nothing may start"));
    for input in [
        json!({}),
        json!({"custom_claim": "     "}),
        json!({"custom_claim": "x".repeat(501)}),
        json!({"custom_claim": "A real question?", "polymarket_market_id": "12"}),
        json!({"custom_claim": "A real question?", "skip_market_lookup": true,
               "confirmed_polymarket_market_id": "known"}),
        json!({"polymarket_market_id": "12", "skip_market_lookup": true}),
        json!({"polymarket_market_id": "a/b"}),
        json!({"polymarket_url": "https://example.org/x"}),
        json!({"polymarket_url": "https://polymarket.com.example.org/event/x"}),
        json!({"polymarket_url": "https://polymarket.com/"}),
        json!({"polymarket_url": "javascript:alert(1)"}),
        json!({"custom_claim": "A real question?", "template_requested": "auto_scan"}),
    ] {
        assert_eq!(status(&analyses, "analyses.create", input.clone()), 422, "{input}");
    }
    assert_eq!(ask(&analyses, "analyses.list", json!({})).unwrap()["total"], 0);
}

#[test]
fn history_filters_before_paging_and_reads_wildcards_literally() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| {});
    add_request(&db, "Fed at 4%?", RequestStatus::Complete);
    add_request(&db, "FED cut?", RequestStatus::Failed);
    add_request(&db, "Other question", RequestStatus::Complete);
    let list = |params| ask(&analyses, "analyses.list", params).unwrap();

    let page = list(json!({"q": "Fed", "limit": 1, "offset": 1, "template": "macro_policy"}));
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["total"], 2);
    assert_eq!(page["status_counts"], json!({"failed": 1, "complete": 1}));
    let page = list(json!({"q": "fed", "state": "failed"}));
    assert_eq!(page["items"][0]["input_text"], "FED cut?");
    assert_eq!((&page["total"], &page["status_counts"]["complete"]), (&json!(1), &json!(1)));
    assert_eq!(list(json!({"q": "%"}))["total"], 1);
}

#[test]
fn an_old_database_error_never_reaches_a_screen() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| {});
    let mut request = add_request(&db, "Failed run?", RequestStatus::Failed);
    let secret = "(psycopg.errors.UndefinedColumn) [parameters: some-secret]";
    request.error_message = Some(secret.into());
    progress::failed(&mut request, "rule_parse", secret);
    let mut s = db.database.session().unwrap();
    request.update(&mut s, &["error_message", "progress_json", "current_stage"]).unwrap();
    s.commit().unwrap();
    for method in ["analyses.list", "analyses.get", "analyses.progress"] {
        let params = if method == "analyses.list" { json!({}) } else { json!({"id": request.id}) };
        let text = ask(&analyses, method, params).unwrap().to_string();
        assert!(!text.contains("some-secret"), "{method}");
        assert!(text.contains("database column"), "{method}");
    }
}

#[test]
fn the_journal_keeps_every_entry_and_a_new_attempt_starts_empty() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| {});
    let request = add_request(&db, "Will it happen?", RequestStatus::Complete);
    let id = request.id;
    let before = json!({"id": id, "prior_probability": 0.35, "intended_action": "no_bet"});
    let after = |decision: &str, conviction: i64| {
        json!({"id": id, "decision": decision, "conviction": conviction,
               "rationale": "The report showed no edge.", "what_changed": "Lowered the prior."})
    };
    assert_eq!(status(&analyses, "analyses.journal_before", before.clone()), 409, "no attempt yet");
    add_run(&db, &request);

    assert_eq!(status(&analyses, "analyses.journal_before", before), 200);
    assert_eq!(status(&analyses, "analyses.journal_after", after("no", 3)), 200);
    assert_eq!(status(&analyses, "analyses.journal_after", after("no_bet", 2)), 200);
    assert_eq!(status(&analyses, "analyses.journal_after", after("no", 6)), 422);
    let too_high = json!({"id": id, "prior_probability": 1.5, "intended_action": "yes"});
    assert_eq!(status(&analyses, "analyses.journal_before", too_high), 422);
    let events = ask(&analyses, "analyses.journal", json!({"id": id})).unwrap();
    let kinds: Vec<_> = events["events"].as_array().unwrap().iter().map(|e| &e["event_type"]).collect();
    assert_eq!(kinds, ["before", "after", "after"]);

    assert_eq!(status(&analyses, "analyses.rerun", json!({"id": id})), 200);
    assert_eq!(status(&analyses, "analyses.journal", json!({"id": id})), 409);
    assert_eq!(ask(&analyses, "analyses.ledger", json!({"id": id})).unwrap()["calls"], json!([]));
}

#[test]
fn only_a_finished_analysis_can_be_reviewed() {
    let db = TestDb::new();
    let analyses = analyses(&db, |_| {});
    let running = add_request(&db, "Still running?", RequestStatus::Running);
    let review = |id: i32| json!({"id": id, "decision": "approve", "note": "Checked."});
    assert_eq!(status(&analyses, "analyses.review", review(running.id)), 409);
    let done = add_request(&db, "Done?", RequestStatus::Complete);
    assert_eq!(status(&analyses, "analyses.review", review(done.id)), 409, "no attempt to review");
    add_run(&db, &done);
    assert_eq!(ask(&analyses, "analyses.review", review(done.id)).unwrap()["note"], "Checked.");
    assert_eq!(status(&analyses, "analyses.review", review(999)), 404);
}

#[test]
fn a_second_app_is_refused_and_another_program_stops_the_restart() {
    let db = TestDb::new();
    let url = db.url();
    let settings = || settings(&[("DATABASE_URL", &url), ("OUTCOME_REFRESH_ENABLED", "false")]);
    let first = Engine::open((*settings()).clone()).unwrap();
    first.start().unwrap();
    let second = Engine::open((*settings()).clone()).unwrap();
    assert!(matches!(second.start(), Err(Error::Unavailable(text)) if text.contains("already open")));
    drop(first);

    let request = add_request(&db, "Whose run is this?", RequestStatus::Running);
    let _python = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    let mut started = second.start();
    for _ in 0..100 {
        if started.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        started = second.start();
    }
    started.unwrap();
    let mut s = db.database.session().unwrap();
    let request = AnalysisRequest::find(&mut s, request.id).unwrap().unwrap();
    assert_eq!(request.status, RequestStatus::Running);
}

#[test]
fn an_outage_gives_up_neither_the_lock_nor_the_analyses() {
    let db = TestDb::new();
    let url = db.url();
    let settings = || settings(&[("DATABASE_URL", &url), ("OUTCOME_REFRESH_ENABLED", "false")]);
    let engine = Engine::open((*settings()).clone()).unwrap();
    engine.start().unwrap();
    let count = || engine.call("analyses.active_count", &json!({}));
    assert_eq!(count().unwrap()["count"], 0);

    // Stopped by the outage, and not one that Rust can research: it fails as soon as it runs.
    let mut request = add_request(&db, "AUTO_SCAN_TRIGGER", RequestStatus::Running);
    let mut s = db.database.session().unwrap();
    request.mode = Mode::Auto;
    request.update(&mut s, &["mode"]).unwrap();
    s.execute(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
         WHERE datname = current_database() AND pid <> pg_backend_pid()",
        &[],
    )
    .unwrap();
    s.commit().unwrap();

    count().unwrap();
    let second = Engine::open((*settings()).clone()).unwrap();
    assert!(matches!(second.start(), Err(Error::Unavailable(text)) if text.contains("already open")));
    for _ in 0..100 {
        if count().unwrap()["count"] == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let request = AnalysisRequest::find(&mut s, request.id).unwrap().unwrap();
    assert_eq!(request.status, RequestStatus::Failed);
}

#[test]
fn the_app_never_guesses_which_database_to_open() {
    let problem =
        crate::Engine::open(ib_core::Settings::from_source(|_| None)).err().expect("no database is set");
    assert_eq!(problem.class(), "OperationalError");
    assert!(problem.to_string().contains("No database is set"), "{problem}");
}
