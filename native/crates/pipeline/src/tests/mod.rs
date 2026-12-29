//! Tests with a fake outside world. `evidence`, `estimates` and `search` need no database.

mod estimates;
mod evidence;
mod runs;
mod search;

use std::sync::{Arc, Mutex};

use ib_core::drafts::SearchSource;
use ib_core::enums::*;
use ib_core::ledger::RunContext;
use ib_core::ports::*;
use ib_core::rows::*;
use ib_core::testing::{TestDb, settings};
use ib_core::{Db, Error, Result, py};
use serde_json::{Value, json};

use crate::questions::{detect_action, detect_template, entity_names, scoring_policy};
use crate::retrieval::blank_source;
use crate::text::domain;
use crate::{Evidence, Processor, questions};

type Answer = dyn Fn(&ModelCall) -> Result<Value> + Send + Sync;

/// A model that answers with a function, or has no key when there is none.
#[derive(Default)]
struct FakeModel {
    answer: Option<Box<Answer>>,
    samples: Option<Result<Vec<f64>>>,
    /// The task and the prompt of every call.
    calls: Mutex<Vec<(String, String)>>,
}

impl FakeModel {
    fn new(answer: impl Fn(&ModelCall) -> Result<Value> + Send + Sync + 'static) -> Self {
        Self { answer: Some(Box::new(answer)), ..Self::default() }
    }

    /// Answers only the blind question, so every other task uses its fixed rules.
    fn blind(samples: Result<Vec<f64>>) -> Self {
        let model = Self::new(|_| Err(Error::runtime("only the blind read is answered")));
        Self { samples: Some(samples), ..model }
    }

    fn tasks(&self) -> Vec<String> {
        self.calls.lock().unwrap().iter().map(|(task, _)| task.clone()).collect()
    }

    fn note(&self, call: &ModelCall) {
        self.calls.lock().unwrap().push((call.task_name.into(), call.user_prompt.into()));
    }
}

impl ModelClient for FakeModel {
    fn provider(&self) -> &str {
        "openai"
    }

    fn model(&self) -> &str {
        "fake"
    }

    fn is_configured(&self) -> bool {
        self.answer.is_some()
    }

    fn generate(&self, _: &Db, _: &RunContext, call: &ModelCall) -> Result<Value> {
        self.note(call);
        self.answer.as_ref().expect("a configured model")(call)
    }

    fn samples(&self, _: &Db, _: &RunContext, call: &ModelCall, count: usize) -> Result<Vec<Value>> {
        self.note(call);
        assert_eq!((count, call.reasoning_effort), (5, "medium"));
        match self.samples.as_ref().expect("samples") {
            Ok(samples) => Ok(samples.iter().map(|p| json!({"p_yes": p, "rationale": "r"})).collect()),
            Err(Error::Budget(text)) => Err(Error::Budget(text.clone())),
            Err(error) => Err(Error::runtime(error.to_string())),
        }
    }
}

#[derive(Default)]
struct FakeSearch {
    results: Vec<SearchSource>,
    is_down: bool,
}

impl SearchClient for FakeSearch {
    fn search(&self, _: &str, limit: usize, _: &[String], _: &str) -> Result<Vec<SearchSource>> {
        if self.is_down {
            return Err(Error::provider("ReadTimeout", "timed out"));
        }
        Ok(self.results.iter().take(limit).cloned().collect())
    }
}

#[derive(Default)]
struct FakeMarkets {
    records: Vec<MarketRecord>,
    prices: Mutex<Vec<PricePoint>>,
}

impl MarketSource for FakeMarkets {
    fn by_id(&self, id: &str) -> Result<Option<MarketRecord>> {
        Ok(self.records.iter().find(|record| record.polymarket_id == id).cloned())
    }

    fn by_url(&self, url: &str) -> Result<Option<MarketRecord>> {
        Ok(self.records.iter().find(|record| record.url.as_deref() == Some(url)).cloned())
    }

    fn search(&self, _: &str, _: usize) -> Result<Vec<MarketRecord>> {
        Ok(self.records.clone())
    }

    fn price_history(&self, token: &str, _: &str) -> Result<Vec<PricePoint>> {
        if token == "404" {
            return Err(Error::MarketFeed("Price history is temporarily unavailable.".into()));
        }
        Ok(self.prices.lock().unwrap().clone())
    }
}

struct NoPages;

impl PageReader for NoPages {
    fn read(&self, _: &str) -> Option<WebPage> {
        None
    }
}

/// A processor without keys and without a network.
fn offline(db: &TestDb) -> Processor {
    Processor {
        database: db.database.clone(),
        settings: settings(&[]),
        openai: Arc::new(FakeModel::default()),
        xai: Arc::new(FakeModel::default()),
        search: Arc::new(FakeSearch::default()),
        markets: Arc::new(FakeMarkets::default()),
        lanes: Vec::new(),
        pages: Arc::new(NoPages),
        enable_remote_calls: false,
    }
}

fn rules(question: &str, family: ClaimFamily) -> RuleParse {
    let (yes_condition, no_condition) = questions::conditions(question, family);
    RuleParse {
        id: 0,
        analysis_request_id: 1,
        market_id: None,
        question_text: question.into(),
        event: question.into(),
        entity_names: entity_names(question).into(),
        action: detect_action(question).into(),
        claim_family: family,
        yes_condition,
        no_condition,
        deadline_text: None,
        deadline_utc: None,
        timezone_text: None,
        resolution_definition: None,
        directional_scoring_policy: serde_json::to_value(scoring_policy(family)).unwrap(),
        official_resolution_source: None,
        fallback_sources: json!([]),
        official_domains: json!([]),
        ambiguity_flags: json!([]),
        clarity_score: 0.8,
        resolution_risk: 0.2,
        suitable_for_auto: false,
        deadline_provenance: json!({}),
        template_detected: detect_template(question),
        created_at: py::now(),
    }
}

fn source(kind: SourceKind, tier: SourceTier, excerpt: &str) -> Source {
    Source { id: 1, ..blank_source(1, kind, tier, "test", excerpt, json!({})) }
}

fn news(tier: SourceTier, excerpt: &str) -> Source {
    source(SourceKind::News, tier, excerpt)
}

fn fact(text: &str, claim_type: ClaimType, directness: Directness) -> FactClaim {
    FactClaim {
        id: 1,
        analysis_run_id: 1,
        source_id: 1,
        passage_id: None,
        normalized_fact: text.into(),
        exact_quote: text.into(),
        claim_type,
        directness,
        event_date: None,
        extracted_timestamp: None,
        verifier_status: VerifierStatus::Supported,
        verifier_notes: None,
        evidence_role: EvidenceRole::Background,
        uniqueness_group: None,
        created_at: py::now(),
    }
}

fn factor(fact_claim_id: i32, stance: Stance, final_weight: f64) -> Factor {
    Factor {
        id: fact_claim_id,
        analysis_run_id: 1,
        fact_claim_id,
        stance,
        strength: Strength::Strong,
        evidence_role: EvidenceRole::DirectSupport,
        used_in_scoring: true,
        exclusion_reason: None,
        source_weight: 0.2,
        freshness_multiplier: 1.0,
        uniqueness_multiplier: 1.0,
        template_multiplier: 0.7,
        final_weight,
        rationale: Some("The evidence is recent.".into()),
        created_at: py::now(),
    }
}

fn result(url: &str, title: &str, excerpt: &str, tier: SourceTier) -> SearchSource {
    SearchSource {
        url: url.into(),
        title: Some(title.into()),
        excerpt: excerpt.into(),
        domain: None,
        published_at: Some(py::now()),
        source_tier: tier,
        is_paywalled: false,
        metadata_json: json!({}),
    }
}

fn market(id: &str, title: &str) -> Market {
    let now = py::now();
    Market {
        id: 0,
        polymarket_id: id.into(),
        title: title.into(),
        url: None,
        rules_text: None,
        description: None,
        yes_bid: Some(0.4),
        yes_ask: Some(0.42),
        no_bid: Some(0.58),
        no_ask: Some(0.6),
        liquidity: None,
        volume_24h: None,
        spread: None,
        expiry_at: None,
        status: Some("active".into()),
        resolved_outcome: None,
        resolved_at: None,
        yes_token_id: None,
        no_token_id: None,
        created_at: now,
        updated_at: now,
    }
}
