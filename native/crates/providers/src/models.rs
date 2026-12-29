//! Questions to OpenAI and xAI that must come back in a fixed JSON shape.
//!
//! An earlier answer to the same question is free. A new one first passes the run's limits,
//! and every attempt goes into the ledger, whether it worked or not.

use std::time::{Duration, Instant};

use ib_core::cache::{self, Key};
use ib_core::enums::ExecutionResultMode;
use ib_core::ledger::{self, ModelCallRecord, RunContext};
use ib_core::ports::{ModelCall, ModelClient};
use ib_core::settings::Secret;
use ib_core::{Db, Error, Result, Session, Settings, log};
use serde_json::{Value, json};

use crate::http::Http;

#[derive(Clone, Copy, PartialEq)]
enum Service {
    OpenAi,
    Xai,
}

pub struct Model {
    service: Service,
    http: Http,
    base_url: String,
    key: Option<Secret>,
    model: String,
}

struct Attempt {
    elapsed: Duration,
    /// What the service sent, even when the answer in it was unusable. It holds the token counts.
    response: Option<Value>,
    result: Result<Value>,
}

impl Model {
    pub fn openai(settings: &Settings, enabled: bool) -> Self {
        let key = settings.openai_api_key.clone().filter(|_| enabled);
        Self::new(Service::OpenAi, &settings.openai_base_url, key, &settings.openai_model, settings)
    }

    pub fn xai(settings: &Settings, enabled: bool) -> Self {
        let key = settings.xai_api_key.clone().filter(|_| enabled);
        Self::new(Service::Xai, &settings.xai_base_url, key, &settings.xai_social_model, settings)
    }

    fn new(service: Service, base_url: &str, key: Option<Secret>, model: &str, settings: &Settings) -> Self {
        Self {
            service,
            http: Http::new(settings.llm_timeout_seconds),
            base_url: base_url.trim_end_matches('/').to_string(),
            key,
            model: model.to_string(),
        }
    }

    fn require_key(&self) -> Result<()> {
        let name = if self.service == Service::OpenAi { "openai" } else { "xAI" };
        if self.is_configured() {
            Ok(())
        } else {
            Err(Error::runtime(format!("{name} client is not configured.")))
        }
    }

    /// The answer's schema in the form this service accepts.
    fn schema(&self, call: &ModelCall) -> Result<Value> {
        let schema =
            serde_json::from_str(call.schema.json).map_err(|error| Error::Internal(error.to_string()))?;
        if self.service == Service::OpenAi { strict_schema(schema) } else { Ok(schema) }
    }

    /// What the cache hashes for one question. Python wrote the same, so its answers still count.
    fn question(&self, call: &ModelCall, schema: &Value) -> Value {
        let mut question = json!({
            "system_prompt": call.system_prompt,
            "user_prompt": call.user_prompt,
            "schema_name": call.schema.name,
            "schema": schema,
        });
        if self.service == Service::Xai {
            question["tools"] = json!(call.tools);
        }
        question
    }

    fn body(&self, call: &ModelCall, schema: &Value) -> Value {
        let messages = json!([
            {"role": "system", "content": call.system_prompt},
            {"role": "user", "content": call.user_prompt},
        ]);
        match self.service {
            // Reasoning models reject a temperature, so none is sent.
            Service::OpenAi => json!({
                "model": self.model,
                "reasoning_effort": call.reasoning_effort,
                "messages": messages,
                "response_format": {
                    "type": "json_schema",
                    "json_schema": {"name": call.schema.name, "strict": true, "schema": schema},
                },
            }),
            // Grok 4.7 cannot turn reasoning off and defaults to "high". A run makes dozens
            // of short judgments, so each one stays quick.
            Service::Xai => json!({
                "model": self.model,
                "reasoning": {"effort": "low"},
                "input": messages,
                "tools": call.tools,
                "text": {
                    "format": {
                        "type": "json_schema",
                        "name": call.schema.name,
                        "schema": schema,
                        "strict": true,
                    }
                },
            }),
        }
    }

    /// Ask the service. This never touches the database.
    fn attempt(&self, call: &ModelCall, body: &Value) -> Attempt {
        let path = if self.service == Service::OpenAi { "chat/completions" } else { "responses" };
        let start = Instant::now();
        let reply = self
            .http
            .post(&format!("{}/{path}", self.base_url), self.key.as_ref(), body)
            .and_then(|reply| reply.success()?.json());
        let (response, result) = match reply {
            Err(error) => (None, Err(error)),
            Ok(response) => {
                let result = self.answer(&response).and_then(|answer| check(call, answer));
                (Some(response), result)
            }
        };
        Attempt { elapsed: start.elapsed(), response, result }
    }

    fn answer(&self, response: &Value) -> Result<Value> {
        let text = match self.service {
            Service::OpenAi => {
                let Some(choice) = response["choices"].get(0) else {
                    return Err(Error::runtime("LLM response did not include any choices."));
                };
                let message = &choice["message"];
                match chat_text(&message["content"]) {
                    None if message["parsed"].is_object() => return Ok(message["parsed"].clone()),
                    None => {
                        return Err(Error::runtime(
                            "Unable to extract structured JSON content from LLM response.",
                        ));
                    }
                    Some(text) => text,
                }
            }
            Service::Xai => responses_text(response).ok_or_else(|| {
                Error::runtime("Unable to extract structured output from xAI Responses API.")
            })?,
        };
        serde_json::from_str(&text).map_err(|_| Error::provider("ValidationError", "The answer is not JSON."))
    }

    fn cached(&self, db: &Db, ctx: &RunContext, call: &ModelCall, hash: &str) -> Result<Option<Value>> {
        let Some(answer) = db.with(|s| cache::get(s, &self.key_for(call, hash)))? else { return Ok(None) };
        self.save(db, call, "Could not record a cached call", |s| {
            let row = self.ledger_row(call, ExecutionResultMode::Model);
            ledger::record_model_call(s, ctx, ModelCallRecord { cache_hit: true, ..row })
        });
        check(call, answer).map(Some)
    }

    /// Put an attempt into the ledger and a good answer into the cache.
    fn finish(
        &self,
        db: &Db,
        ctx: &RunContext,
        call: &ModelCall,
        hash: &str,
        attempt: Attempt,
    ) -> Result<Value> {
        let row = |mode| ModelCallRecord {
            elapsed: attempt.elapsed,
            response: attempt.response.as_ref(),
            ..self.ledger_row(call, mode)
        };
        match attempt.result {
            Ok(answer) => {
                // The answer is paid for. Trouble saving it is no reason to lose it.
                self.save(db, call, "A call worked but could not be saved", |s| {
                    ledger::record_model_call(s, ctx, row(ExecutionResultMode::Model))?;
                    cache::put(s, &self.key_for(call, hash), &answer)?;
                    s.commit()
                });
                Ok(answer)
            }
            Err(error) => {
                self.save(db, call, "Could not record a failed call", |s| {
                    let row = row(ExecutionResultMode::Failed);
                    ledger::record_model_call(s, ctx, ModelCallRecord { error: Some(&error), ..row })
                });
                Err(error)
            }
        }
    }

    /// A failed write is logged and undone, so the shared session stays usable.
    fn save(&self, db: &Db, call: &ModelCall, problem: &str, work: impl FnOnce(&mut Session) -> Result<()>) {
        let saved = db.with(|s| {
            work(s).inspect_err(|_| {
                let _ = s.rollback();
            })
        });
        if let Err(error) = saved {
            log(format!("{problem} ({}, {}, {}).", self.provider(), call.task_name, error.class()));
        }
    }

    fn key_for<'a>(&'a self, call: &ModelCall<'a>, hash: &'a str) -> Key<'a> {
        Key {
            provider: self.provider(),
            model: &self.model,
            task_name: call.task_name,
            prompt_version: call.prompt_version,
            input_hash: hash,
        }
    }

    fn ledger_row<'a>(
        &'a self,
        call: &ModelCall<'a>,
        result_mode: ExecutionResultMode,
    ) -> ModelCallRecord<'a> {
        ModelCallRecord {
            provider: self.provider(),
            model: &self.model,
            task_name: call.task_name,
            prompt_version: call.prompt_version,
            result_mode,
            elapsed: Duration::ZERO,
            cache_hit: false,
            response: None,
            error: None,
            detail: match self.service {
                Service::OpenAi => json!({}),
                Service::Xai => json!({"tools_path": !call.tools.is_empty()}),
            },
        }
    }
}

impl ModelClient for Model {
    fn provider(&self) -> &str {
        match self.service {
            Service::OpenAi => "openai",
            Service::Xai => "xai",
        }
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn is_configured(&self) -> bool {
        self.key.is_some() && !self.model.is_empty()
    }

    fn generate(&self, db: &Db, ctx: &RunContext, call: &ModelCall) -> Result<Value> {
        self.require_key()?;
        let schema = self.schema(call)?;
        let hash = cache::hash(&self.question(call, &schema));
        if let Some(answer) = self.cached(db, ctx, call, &hash)? {
            return Ok(answer);
        }
        db.with(|s| ledger::enforce_budget(s, ctx, call.task_name))?;
        self.finish(db, ctx, call, &hash, self.attempt(call, &self.body(call, &schema)))
    }

    /// Each sample has its own cache entry and ledger row.
    fn samples(&self, db: &Db, ctx: &RunContext, call: &ModelCall, count: usize) -> Result<Vec<Value>> {
        self.require_key()?;
        let body = self.body(call, &self.schema(call)?);
        let mut answers = Vec::new();
        let mut missing = Vec::new();
        for sample in 0..count {
            let mut numbered = body.clone();
            numbered["sample"] = sample.into();
            let hash = cache::hash(&numbered);
            match self.cached(db, ctx, call, &hash)? {
                Some(answer) => answers.push(answer),
                None => missing.push(hash),
            }
        }
        if missing.is_empty() {
            return Ok(answers);
        }
        db.with(|s| ledger::enforce_budget(s, ctx, call.task_name))?;
        let attempts: Vec<Attempt> = std::thread::scope(|scope| {
            let threads: Vec<_> = missing.iter().map(|_| scope.spawn(|| self.attempt(call, &body))).collect();
            threads.into_iter().filter_map(|thread| thread.join().ok()).collect()
        });
        for (hash, attempt) in missing.iter().zip(attempts) {
            match self.finish(db, ctx, call, hash, attempt) {
                Ok(answer) => answers.push(answer),
                Err(error) => log(format!(
                    "One {} sample for {} failed ({}).",
                    self.provider(),
                    call.task_name,
                    error.class()
                )),
            }
        }
        Ok(answers)
    }
}

fn check(call: &ModelCall, answer: Value) -> Result<Value> {
    (call.schema.validate)(answer).map_err(|text| Error::provider("ValidationError", text))
}

/// The text of a chat message, which is plain or split into parts.
fn chat_text(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    let parts: Vec<_> = content.as_array()?.iter().filter_map(|part| part["text"].as_str()).collect();
    (!parts.is_empty()).then(|| parts.concat())
}

/// The first text that is not blank in an xAI answer.
fn responses_text(response: &Value) -> Option<String> {
    let filled = |text: &Value| text.as_str().filter(|text| !text.trim().is_empty()).map(str::to_string);
    filled(&response["output_text"]).or_else(|| {
        let messages = response["output"].as_array()?.iter().filter(|item| item["type"] == "message");
        let mut parts = messages.filter_map(|item| item["content"].as_array()).flatten();
        parts.find_map(|part| filled(&part["text"]).filter(|_| part["type"] == "output_text"))
    })
}

/// OpenAI's strict mode wants every field required, no defaults and no free-form objects.
pub fn strict_schema(schema: Value) -> Result<Value> {
    match schema {
        Value::Array(items) => items.into_iter().map(strict_schema).collect(),
        Value::Object(fields) => {
            let mut fields = fields
                .into_iter()
                .filter(|(name, _)| name != "default")
                .map(|(name, value)| Ok((name, strict_schema(value)?)))
                .collect::<Result<serde_json::Map<_, _>>>()?;
            if fields.get("type").is_some_and(|kind| kind == "object") || fields.contains_key("properties") {
                if !matches!(
                    fields.get("additionalProperties"),
                    None | Some(Value::Null | Value::Bool(false))
                ) {
                    let text = "OpenAI strict JSON schemas do not support free-form objects.";
                    return Err(Error::provider("ValueError", text));
                }
                fields.insert("additionalProperties".into(), false.into());
                if let Some(names) = fields.get("properties").and_then(Value::as_object) {
                    let names: Value = names.keys().cloned().collect();
                    fields.insert("required".into(), names);
                }
            }
            Ok(Value::Object(fields))
        }
        other => Ok(other),
    }
}
