use std::sync::{Arc, Barrier};
use std::time::Duration;

use chrono::TimeDelta;
use ib_core::drafts::{Draft, RuleParseDraft};
use ib_core::enums::{ExecutionResultMode, RequestStatus};
use ib_core::ledger::{self, ModelCallRecord, RunContext};
use ib_core::parallel;
use ib_core::ports::{ModelCall, ModelClient, Schema};
use ib_core::rows::ExecutionEvent;
use ib_core::testing::{TestDb, settings};
use ib_core::{Db, Error, Settings, py};
use serde_json::{Value, json};

use super::{seed, server::Server};
use crate::models::{Model, strict_schema};

const SIMPLE: Schema = Schema {
    name: "SimpleDraft",
    json: r#"{"properties": {"value": {"title": "Value", "type": "string"}}, "required": ["value"],
              "title": "SimpleDraft", "type": "object"}"#,
    validate: |reply| match reply["value"].as_str() {
        Some(value) => Ok(json!({"value": value})),
        None => Err("value is missing".into()),
    },
};

fn call(task: &'static str) -> ModelCall<'static> {
    ModelCall {
        task_name: task,
        prompt_version: "v2",
        system_prompt: "s",
        user_prompt: "u",
        reasoning_effort: "low",
        tools: Vec::new(),
        schema: SIMPLE,
    }
}

fn chat(content: &str) -> (u16, Value) {
    let usage = json!({"prompt_tokens": 10, "completion_tokens": 5});
    (200, json!({"choices": [{"message": {"content": content}}], "usage": usage}))
}

/// A running analysis whose calls go into the ledger.
struct Run {
    db: Db,
    ctx: RunContext,
    _test: TestDb,
}

impl Run {
    fn new(settings: &Arc<Settings>) -> Self {
        let test = TestDb::new();
        let mut s = test.database.session().unwrap();
        let request = seed::request(&mut s, None, RequestStatus::Running);
        s.commit().unwrap();
        Self { db: Db::new(s), ctx: RunContext::new(Some(request.id), settings.clone()), _test: test }
    }

    fn events(&self) -> Vec<ExecutionEvent> {
        self.db.with(|s| ExecutionEvent::select(s, "ORDER BY id", &[])).unwrap()
    }

    fn drop_table(&self, name: &str) {
        self.db.with(|s| s.batch(&format!("DROP TABLE {name}")).and_then(|()| s.commit())).unwrap();
    }
}

#[test]
fn openai_schemas_are_strict_at_every_level() {
    let schema = strict_schema(json!({
        "$defs": {"Nested": {
            "type": "object",
            "properties": {"note": {"anyOf": [{"type": "string"}, {"type": "null"}], "default": null}},
        }},
        "type": "object",
        "properties": {"title": {"type": "string"}, "nested": {"$ref": "#/$defs/Nested"}},
        "required": ["title"],
    }))
    .unwrap();
    assert_eq!(schema["required"], json!(["title", "nested"]));
    assert_eq!(schema["additionalProperties"], false);
    let nested = &schema["$defs"]["Nested"];
    assert_eq!((&nested["required"], &nested["additionalProperties"]), (&json!(["note"]), &json!(false)));
    assert!(nested["properties"]["note"].get("default").is_none());

    let free = json!({"properties": {"metadata": {"type": "object", "additionalProperties": true}}});
    assert_eq!(strict_schema(free).unwrap_err().class(), "ValueError");

    let parse = strict_schema(serde_json::from_str(RuleParseDraft::SCHEMA).unwrap()).unwrap();
    let policy = &parse["$defs"]["DirectionalScoringPolicyDraft"];
    assert_eq!(policy["additionalProperties"], false);
    assert_eq!(policy["required"], json!(["allowed_roles", "commentary_mode", "procedural_mode"]));
    assert_eq!(policy["properties"]["procedural_mode"]["const"], "uncertainty_only");
    assert!(parse["required"].as_array().unwrap().contains(&json!("search_query")));
}

#[test]
fn a_question_is_paid_once_and_then_answered_from_the_cache() {
    let server = Server::new(|_| chat(r#"{"value": "ok", "extra": 1}"#));
    let settings = server.settings(&[("OPENAI_MODEL", "test-model")]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    for _ in 0..2 {
        assert_eq!(client.generate(&run.db, &run.ctx, &call("rule_parse")).unwrap(), json!({"value": "ok"}));
    }
    let asked = server.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].path, "/chat/completions");
    assert_eq!(asked[0].headers["authorization"], "Bearer dummy-key");
    let mut schema: Value = serde_json::from_str(SIMPLE.json).unwrap();
    schema["additionalProperties"] = false.into();
    let format = json!({"name": "SimpleDraft", "strict": true, "schema": schema});
    // Also proves that no temperature is sent.
    assert_eq!(
        asked[0].body,
        json!({
            "model": "test-model",
            "reasoning_effort": "low",
            "messages": [{"role": "system", "content": "s"}, {"role": "user", "content": "u"}],
            "response_format": {"type": "json_schema", "json_schema": format},
        })
    );
    let events = run.events();
    let seen: Vec<_> = events.iter().map(|e| (e.cache_hit, e.prompt_tokens, e.completion_tokens)).collect();
    assert_eq!(seen, [(false, 10, 5), (true, 0, 0)]);
    assert_eq!((events[0].estimated_cost_usd, events[1].estimated_cost_usd), (0.00007, 0.0));
}

#[test]
fn grok_keeps_its_reasoning_low_and_can_search() {
    let server = Server::new(|_| {
        let part = json!({"type": "output_text", "text": r#"{"value": "ok"}"#});
        let output = json!([{"type": "reasoning"}, {"type": "message", "content": [part]}]);
        (200, json!({"output": output, "usage": {"input_tokens": 7, "output_tokens": 3}}))
    });
    let settings = server.settings(&[("XAI_SOCIAL_MODEL", "grok-test")]);
    let (run, client) = (Run::new(&settings), Model::xai(&settings, true));
    let tools = vec![json!({"type": "x_search"})];
    let question =
        ModelCall { reasoning_effort: "high", tools: tools.clone(), ..call("social_intelligence") };
    assert_eq!(client.generate(&run.db, &run.ctx, &question).unwrap(), json!({"value": "ok"}));
    let asked = &server.asked()[0];
    assert_eq!(asked.path, "/responses");
    assert_eq!(asked.body["reasoning"], json!({"effort": "low"}));
    assert_eq!(asked.body["tools"], json!(tools));
    assert_eq!(asked.body["text"]["format"]["schema"], serde_json::from_str::<Value>(SIMPLE.json).unwrap());
    let event = &run.events()[0];
    assert_eq!((event.prompt_tokens, &event.detail_json), (7, &json!({"tools_path": true})));
}

#[test]
fn a_paid_answer_survives_a_failed_save() {
    let server = Server::new(|_| chat(r#"{"value": "ok"}"#));
    let settings = server.settings(&[]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    // The cache is read before the call, so only the ledger can fail here.
    run.drop_table("execution_events");
    let ctx = RunContext::new(None, settings.clone());
    let broken = Model::openai(&settings, true);
    assert_eq!(broken.generate(&run.db, &ctx, &call("rule_parse")).unwrap()["value"], "ok");

    let question = ModelCall { user_prompt: "other", ..call("rule_parse") };
    let refused = client.generate(&run.db, &run.ctx, &question).unwrap_err();
    assert_eq!(refused.class(), "DatabaseError", "without a ledger there is no limit, so nothing is asked");
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn every_failure_has_the_class_name_python_stored() {
    let cases = [
        ((429, json!({"error": "dummy-key"})), "HTTPStatusError"),
        (chat("not JSON"), "ValidationError"),
        (chat("{}"), "ValidationError"),
        ((200, json!({"choices": []})), "RuntimeError"),
        ((200, json!({"choices": [{"message": {"content": null}}]})), "RuntimeError"),
    ];
    let (answers, classes): (Vec<_>, Vec<_>) = cases.into_iter().unzip();
    let server = Server::in_turn(answers);
    let settings = server.settings(&[]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    for class in &classes {
        let error = client.generate(&run.db, &run.ctx, &call("fact_verify")).unwrap_err();
        assert_eq!(error.class(), *class);
        assert!(!format!("{error:?}").contains("dummy-key"));
    }
    let events = run.events();
    assert_eq!(events.iter().map(|e| e.error_class.as_deref().unwrap()).collect::<Vec<_>>(), classes);
    assert!(events.iter().all(|e| e.result_mode == ExecutionResultMode::Failed));
    // An unusable answer still cost its tokens.
    assert_eq!((events[0].prompt_tokens, events[1].prompt_tokens), (0, 10));

    let slow = Server::new(|_| {
        std::thread::sleep(Duration::from_secs(2));
        chat("{}")
    });
    let settings = slow.settings(&[("LLM_TIMEOUT_SECONDS", "0.2")]);
    let error = Model::openai(&settings, true).generate(&run.db, &run.ctx, &call("x")).unwrap_err();
    assert_eq!(error.class(), "ReadTimeout");
    let settings = slow.settings(&[("OPENAI_BASE_URL", "http://127.0.0.1:1")]);
    let error = Model::openai(&settings, true).generate(&run.db, &run.ctx, &call("x")).unwrap_err();
    assert_eq!(error.class(), "ConnectError");
}

#[test]
fn without_a_key_nothing_is_asked() {
    let server = Server::new(|_| chat("{}"));
    let settings = server.settings(&[("XAI_API_KEY", "")]);
    let run = Run::new(&settings);
    for client in [Model::openai(&settings, false), Model::xai(&settings, true)] {
        assert!(!client.is_configured());
        let error = client.generate(&run.db, &run.ctx, &call("rule_parse")).unwrap_err();
        assert!(error.to_string().ends_with("client is not configured."));
    }
    assert_eq!((server.asked().len(), run.events().len()), (0, 0));
}

#[test]
fn an_answer_can_come_in_parts() {
    let parts = json!([{"type": "output_text", "text": r#"{"value": "#}, {"text": r#""ok"}"#}]);
    let server = Server::in_turn(vec![
        (200, json!({"choices": [{"message": {"content": parts}}]})),
        (200, json!({"choices": [{"message": {"parsed": {"value": "ok"}}}]})),
    ]);
    let settings = server.settings(&[]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    for user_prompt in ["one", "two"] {
        let question = ModelCall { user_prompt, ..call("rule_parse") };
        assert_eq!(client.generate(&run.db, &run.ctx, &question).unwrap()["value"], "ok");
    }
}

#[test]
fn samples_run_together_and_each_has_its_own_cache_entry() {
    let together = Barrier::new(5);
    let server = Server::new(move |_| {
        // Hangs, and so times out, unless all five requests are in flight at once.
        together.wait();
        chat(r#"{"value": "ok"}"#)
    });
    let settings = server.settings(&[("LLM_TIMEOUT_SECONDS", "5")]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    let question = ModelCall { reasoning_effort: "medium", ..call("blind_probability") };
    for _ in 0..2 {
        assert_eq!(client.samples(&run.db, &run.ctx, &question, 5).unwrap().len(), 5);
        assert_eq!(server.asked().len(), 5);
    }
    assert!(server.asked().iter().all(|asked| asked.body["reasoning_effort"] == "medium"));
    assert!(server.asked().iter().all(|asked| asked.body.get("sample").is_none()));
    assert_eq!(run.events().iter().filter(|event| event.cache_hit).count(), 5);
    let saved = run.db.with(|s| s.query("SELECT input_hash FROM model_response_caches", &[])).unwrap();
    assert_eq!(saved.len(), 5);
}

#[test]
fn failed_samples_are_recorded_and_left_out() {
    let failed = (500, json!({}));
    let server = Server::in_turn(vec![failed.clone(), failed, chat(r#"{"value": "ok"}"#)]);
    let settings = server.settings(&[]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    assert_eq!(client.samples(&run.db, &run.ctx, &call("blind_probability"), 5).unwrap().len(), 3);
    let failed = run.events().iter().filter(|event| event.result_mode == ExecutionResultMode::Failed).count();
    assert_eq!((run.events().len(), failed), (5, 2));
}

#[test]
fn parallel_calls_share_one_session_and_stop_at_the_limit() {
    let server = Server::new(|_| {
        std::thread::sleep(Duration::from_millis(20));
        chat(r#"{"value": "ok"}"#)
    });
    let settings = server.settings(&[("MAX_RUN_CALLS", "10")]);
    let (run, client) = (Run::new(&settings), Model::openai(&settings, true));
    let prompts: Vec<String> = (0..40).map(|n| format!("question {n}")).collect();
    let result = parallel::map(&prompts, |prompt| {
        client.generate(&run.db, &run.ctx, &ModelCall { user_prompt: prompt, ..call("fact_verify") })
    });
    assert!(matches!(result, Err(Error::Budget(text)) if text.contains("call_limit")));
    let calls = run.events().iter().filter(|event| event.event_kind == "model_call").count();
    // Only calls already in flight can go past the limit.
    assert!((10..=15).contains(&calls), "{calls}");
    assert_eq!(server.asked().len(), calls);
}

#[test]
fn the_limit_ignores_cached_answers_and_earlier_attempts() {
    let run = Run::new(&settings(&[("MAX_RUN_CALLS", "1")]));
    let record = |cache_hit| {
        let call = ModelCallRecord {
            provider: "openai",
            model: "test",
            task_name: "rule_parse",
            prompt_version: "v1",
            result_mode: ExecutionResultMode::Model,
            elapsed: Duration::ZERO,
            cache_hit,
            response: None,
            error: None,
            detail: json!({}),
        };
        run.db.with(|s| ledger::record_model_call(s, &run.ctx, call)).unwrap();
    };
    let allowed = || run.db.with(|s| ledger::enforce_budget(s, &run.ctx, "rule_parse")).is_ok();
    record(false);
    let yesterday = py::now() - TimeDelta::days(1);
    run.db.with(|s| s.execute("UPDATE execution_events SET created_at = $1", &[&yesterday])).unwrap();
    record(true);
    assert!(allowed());
    record(false);
    assert!(!allowed());
    assert_eq!(run.events().len(), 4);
}

#[test]
fn cost_uses_the_providers_charge_or_the_known_rates() {
    let settings = settings(&[
        ("OPENAI_INPUT_USD_PER_MILLION", "0.75"),
        ("OPENAI_CACHED_USD_PER_MILLION", "0.075"),
        ("OPENAI_OUTPUT_USD_PER_MILLION", "4.5"),
    ]);
    let cached = json!({"usage": {"prompt_tokens_details": {"cached_tokens": 500}}});
    let charged = json!({"usage": {"cost_in_usd_ticks": "90000000"}});
    for (provider, tokens_in, tokens_out, reply, expected) in [
        ("openai", 1000, 100, &cached, 0.0008625),
        ("xai", 1000, 100, &Value::Null, 0.0026),
        ("xai", 200_000, 100, &Value::Null, 0.8012),
        ("xai", 12, 5, &charged, 0.009),
    ] {
        assert_eq!(ledger::estimate_cost(&settings, provider, tokens_in, tokens_out, reply), expected);
    }
}
