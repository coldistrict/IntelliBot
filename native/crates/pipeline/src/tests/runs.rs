//! Whole analyses against a real database.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ib_core::drafts::RuleParseDraft;
use ib_core::ledger::{self, ModelCallRecord};
use ib_core::{Session, progress};

use super::*;
use crate::rules::fallback_rules;

const CLAIM: &str = "Will the Federal Reserve cut interest rates by June 2038?";

fn add_request(db: &TestDb, text: &str, change: impl Fn(&mut AnalysisRequest)) -> i32 {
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
        template_selected: None,
        status: RequestStatus::Queued,
        current_stage: Some("queued".into()),
        error_message: None,
        started_at: None,
        completed_at: None,
        created_at: now,
        updated_at: now,
    };
    change(&mut request);
    save(db, |s| request.insert(s));
    request.id
}

fn save<T>(db: &TestDb, work: impl FnOnce(&mut Session) -> Result<T>) -> T {
    let mut s = db.database.session().unwrap();
    let result = work(&mut s).unwrap();
    s.commit().unwrap();
    result
}

fn request(db: &TestDb, id: i32) -> AnalysisRequest {
    save(db, |s| AnalysisRequest::find(s, id)).unwrap()
}

/// The finished run of a request.
fn finished(db: &TestDb, id: i32) -> AnalysisRun {
    let request = request(db, id);
    assert_eq!(request.status, RequestStatus::Complete, "{:?}", request.error_message);
    save(db, |s| AnalysisRun::select(s, "WHERE request_id = $1 ORDER BY id DESC LIMIT 1", &[&id])).remove(0)
}

fn events(db: &TestDb, request_id: i32) -> Vec<ExecutionEvent> {
    save(db, |s| ExecutionEvent::select(s, "WHERE request_id = $1 ORDER BY id", &[&request_id]))
}

fn count(db: &TestDb, table: &str) -> i64 {
    save(db, |s| s.query_one(&format!("SELECT count(*) FROM {table}"), &[])).get(0)
}

fn fed_statement(number: usize) -> SearchSource {
    let text = format!(
        "Statement {number}: core inflation rose again and remains sticky, the Federal Reserve said. \
         Officials said strong inflation leaves no case to cut interest rates before June 2038."
    );
    let url = format!("https://www.federalreserve.gov/statement-{number}");
    result(&url, &format!("Federal Reserve statement {number}"), &text, SourceTier::OfficialPrimary)
}

fn statements(count: usize) -> Arc<FakeSearch> {
    Arc::new(FakeSearch { results: (0..count).map(fed_statement).collect(), is_down: false })
}

#[test]
fn an_analysis_without_keys_finishes_and_says_so() {
    let db = TestDb::new();
    let id = add_request(&db, "Will the Fed cut rates by June?", |request| {
        request.template_requested = Some(TemplateKey::MacroPolicy);
    });
    offline(&db).process_request(id);

    let run = finished(&db, id);
    assert_eq!(run.recommendation_label, RecommendationLabel::AnalysisOnly);
    assert_eq!(run.template_selected, TemplateKey::MacroPolicy);
    assert_eq!(run.quality_state, RunQuality::Invalid);
    assert_eq!(run.attempt_reason, AttemptReason::Original);
    assert!(run.final_summary.is_some() && run.blind_p_hat.is_none());
    let request = request(&db, id);
    assert_eq!(request.current_stage.as_deref(), Some("complete"));
    assert_eq!(progress::snapshot(&request)["percent_complete"], 100);
    for table in [
        "sources",
        "documents",
        "passages",
        "fact_claims",
        "factors",
        "social_intel_summaries",
        "recommendations",
        "published_forecasts",
    ] {
        assert!(count(&db, table) >= 1, "{table} is empty");
    }
    let fallbacks: Vec<_> = events(&db, id)
        .into_iter()
        .filter(|event| event.result_mode == ExecutionResultMode::DeterministicFallback)
        .collect();
    assert!(fallbacks.len() >= 4);
    assert!(fallbacks.iter().all(|event| event.error_class.as_deref() == Some("ProviderNotConfigured")));

    offline(&db).process_request(id);
    assert_eq!(finished(&db, id).attempt_reason, AttemptReason::IntentionalRerun);
    let forecasts = save(&db, |s| PublishedForecast::select(s, "ORDER BY id", &[]));
    assert_eq!(forecasts.iter().map(|forecast| forecast.is_repeat).collect::<Vec<_>>(), [false, true]);
}

struct BrokenLane;

impl RetrievalLane for BrokenLane {
    fn name(&self) -> &str {
        "fred"
    }

    fn retrieve(&self, _: &RuleParse) -> Result<Vec<SearchSource>> {
        Err(Error::provider("ValueError", "malformed FRED response"))
    }
}

#[test]
fn a_broken_data_feed_is_noted_and_does_not_stop_the_run() {
    let db = TestDb::new();
    let id = add_request(&db, "Will the Federal Reserve cut rates at its next meeting?", |_| {});
    Processor { lanes: vec![Arc::new(BrokenLane)], ..offline(&db) }.process_request(id);
    finished(&db, id);
    let events = events(&db, id);
    let lane = events.iter().find(|event| event.provider.as_deref() == Some("fred")).unwrap();
    assert_eq!(lane.result_mode, ExecutionResultMode::Failed);
    assert_eq!(lane.error_class.as_deref(), Some("ValueError"));
}

#[test]
fn web_searches_use_the_words_of_the_model_and_are_noted() {
    let db = TestDb::new();
    let run = |query: &'static str, search: Arc<FakeSearch>| {
        let id = add_request(&db, CLAIM, |_| {});
        let draft = RuleParseDraft { search_query: query.into(), ..fallback_rules(&request(&db, id), None) };
        let draft = serde_json::to_value(draft).unwrap();
        let openai = FakeModel::new(move |call| match call.task_name {
            "rule_parse" => Ok(draft.clone()),
            _ => Err(Error::provider("ConnectError", "provider down")),
        });
        let openai = Arc::new(FakeModel { samples: Some(Ok(vec![0.5; 5])), ..openai });
        Processor { openai, search, ..offline(&db) }.process_request(id);
        let mut events = events(&db, id);
        events.retain(|event| event.event_kind == "web_search");
        (events, finished(&db, id).quality_reasons.to_string())
    };
    // News, official sites and everything else.
    let (found, reasons) = run(" Fed rate cut 2038 ", statements(2));
    assert_eq!(found.len(), 3);
    for event in &found {
        assert_eq!((&*event.stage_key, event.provider.as_deref()), ("retrieval", Some("tavily")));
        assert_eq!((event.result_mode, event.prompt_tokens), (ExecutionResultMode::Model, 0));
        assert_eq!(
            (&event.detail_json["query"], &event.detail_json["found"]),
            (&json!("Fed rate cut 2038"), &json!(2))
        );
    }
    assert!(!reasons.contains("web_search"));

    let (found, reasons) = run("", Arc::new(FakeSearch { is_down: true, ..FakeSearch::default() }));
    assert!(found.iter().all(|event| event.detail_json["query"] == "the Federal Reserve cut interest rates"));
    assert!(found.iter().all(|event| event.error_class.as_deref() == Some("ReadTimeout")));
    assert!(reasons.contains("web_search"), "a search that failed is a step that failed: {reasons}");
}

#[test]
fn a_failure_is_explained_without_its_details() {
    let db = TestDb::new();
    let secret = || Error::provider("ConnectError", "https://user:secret@example.org refused");
    struct Broken(fn() -> Error);
    impl MarketSource for Broken {
        fn by_id(&self, _: &str) -> Result<Option<MarketRecord>> {
            Err((self.0)())
        }
        fn by_url(&self, _: &str) -> Result<Option<MarketRecord>> {
            Err((self.0)())
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<MarketRecord>> {
            Err((self.0)())
        }
        fn price_history(&self, _: &str, _: &str) -> Result<Vec<PricePoint>> {
            Err((self.0)())
        }
    }
    let id = add_request(&db, CLAIM, |_| {});
    Processor { markets: Arc::new(Broken(secret)), ..offline(&db) }.process_request(id);
    let failed = request(&db, id);
    assert_eq!(failed.status, RequestStatus::Failed);
    assert_eq!(failed.current_stage.as_deref(), Some("market_lookup"));
    assert_eq!(failed.error_message.as_deref(), Some(progress::INTERNAL_ERROR));
    assert_eq!(failed.progress_json["stages"]["market_lookup"]["status"], "failed");
    assert!(!failed.progress_json.to_string().contains("secret"));

    let retired = add_request(&db, "AUTO_SCAN_TRIGGER", |request| request.mode = Mode::Auto);
    offline(&db).process_request(retired);
    let message = request(&db, retired).error_message.unwrap();
    assert_eq!(message, "Auto-scan was retired. Select a market or enter a claim.");
    offline(&db).process_request(12345);
}

#[test]
fn a_claim_links_to_the_market_that_asks_the_same() {
    let db = TestDb::new();
    let title = "Will the Fed cut rates by June 2026?";
    let records = vec![MarketRecord::from(&Market {
        yes_bid: Some(0.81),
        yes_ask: Some(0.83),
        rules_text: Some("Resolves YES if the Federal Reserve cuts the target rate by June 2026.".into()),
        ..market("fed-cut", title)
    })];
    let markets = Arc::new(FakeMarkets { records, ..FakeMarkets::default() });
    let id = add_request(&db, title, |_| {});
    Processor { markets: markets.clone(), ..offline(&db) }.process_request(id);
    let run = finished(&db, id);
    assert_eq!(run.market_mid_prob, Some(0.82));
    assert_eq!(run.market_match_json["linked_market_id"], "fed-cut");
    assert_eq!(count(&db, "snapshots"), 1);

    let alone =
        add_request(&db, title, |request| request.input_payload = json!({"skip_market_lookup": true}));
    Processor { markets, ..offline(&db) }.process_request(alone);
    assert_eq!(finished(&db, alone).market_id, None);
}

/// The dates on their way from the market and the page through the models into the database.
#[test]
fn the_dates_reach_every_model_and_are_saved() {
    let title = "Will Bitcoin dip to $47,500 in December 2038?";
    let excerpt = "Bitcoin slips again. ".repeat(6);
    let page = SearchSource {
        published_at: py::parse_time("2038-12-29T08:00:00Z"),
        ..result("https://coins.org/a", "Bitcoin slips", &excerpt, SourceTier::ReputableNews)
    };
    struct Coins;
    impl PageReader for Coins {
        fn read(&self, _: &str) -> Option<WebPage> {
            let text = "Bitcoin fell to $47,120 on December 5 and trades at $47,676 today. ".repeat(6);
            Some(WebPage { text: Some(text), published_at: py::parse_time("2038-12-28T08:00:00Z") })
        }
    }
    let db = TestDb::new();
    let rules = |request: &AnalysisRequest| RuleParseDraft {
        starts_utc: py::parse_time("2038-12-24T17:17:00Z"),
        ..fallback_rules(request, None)
    };
    let id = add_request(&db, title, |request| {
        request.input_type = InputType::MarketId;
        request.input_text = "coins".into();
    });
    let draft =
        serde_json::to_value(rules(&AnalysisRequest { input_text: title.into(), ..request(&db, id) }));
    let draft = draft.unwrap();
    let answer = move |call: &ModelCall| {
        let is_low = call.user_prompt.contains("fact: Bitcoin fell");
        let fact = |text: &str, day: Value| {
            json!({"normalized_fact": text, "exact_quote": text, "claim_type": "fact",
                   "directness": "direct", "event_date": day})
        };
        Ok(match call.task_name {
            "rule_parse" => draft.clone(),
            "fact_extract" => json!({"facts": [
                fact("Bitcoin fell to $47,120 on December 5.", json!("2038-12-05")),
                fact("Bitcoin trades at $47,676.", json!("28 December")),
            ]}),
            "fact_verify" => json!({"verifier_status": "supported"}),
            "evidence_role" => json!({"evidence_role": "background"}),
            "evidence_adjudication" => json!({
                "stance": "yes", "strength": "medium", "used_in_scoring": true, "rationale": "r",
                "evidence_role": if is_low { "outcome" } else { "background" },
                "relevance_score": 0.8, "reliability_score": 0.8, "directional_score": 0.4,
            }),
            _ => return Err(Error::provider("ConnectError", "provider down")),
        })
    };
    let openai = Arc::new(FakeModel { samples: Some(Ok(vec![0.7; 5])), ..FakeModel::new(answer) });
    let expiry_at = py::parse_time("2039-01-01T05:00:00Z");
    let market = Market { expiry_at, ..market("coins", title) };
    let created_at = py::parse_time("2038-12-24T17:17:00Z");
    let records = vec![MarketRecord { created_at, ..MarketRecord::from(&market) }];
    Processor {
        openai: openai.clone(),
        search: Arc::new(FakeSearch { results: vec![page], is_down: false }),
        markets: Arc::new(FakeMarkets { records, ..FakeMarkets::default() }),
        pages: Arc::new(Coins),
        enable_remote_calls: true,
        ..offline(&db)
    }
    .process_request(id);

    let run = finished(&db, id);
    let calls = openai.calls.lock().unwrap();
    let asked = |task: &str, line: &str| {
        let mut prompts = calls.iter().filter(|(name, _)| name == task).map(|(_, prompt)| prompt).peekable();
        assert!(prompts.peek().is_some() && prompts.all(|prompt| prompt.contains(line)), "{task}: {line}");
    };
    asked("rule_parse", "market_opened: 2038-12-24T17:17:00+00:00\n");
    for task in ["fact_extract", "fact_verify", "evidence_role", "evidence_adjudication"] {
        if task != "fact_verify" {
            asked(task, "events_count_from: 2038-12-24\n");
            asked(task, &format!("today_utc: {}\n", py::now().date_naive()));
        }
    }
    let news = |(task, prompt): &&(String, String)| task != "rule_parse" && prompt.contains("47,120");
    for (task, prompt) in calls.iter().filter(news).filter(|(task, _)| task != "blind_probability") {
        assert!(prompt.contains("source_published: 2038-12-28\n"), "{task} takes the date of the page");
    }
    let low = calls
        .iter()
        .find(|(task, prompt)| task == "evidence_adjudication" && prompt.contains("fact: Bitcoin fell"));
    assert!(low.unwrap().1.contains("event_date: 2038-12-05\n"));
    asked("blind_probability", "event_date=2038-12-05 published=2038-12-28");

    let provenance = save(&db, |s| RuleParse::find(s, run.rule_parse_id)).unwrap().deadline_provenance;
    assert_eq!(provenance["starts_utc"], "2038-12-24T17:17:00+00:00");
    let facts = save(&db, |s| FactClaim::select(s, "WHERE analysis_run_id = $1 ORDER BY id", &[&run.id]));
    let days: Vec<_> = facts.iter().map(|fact| fact.event_date).collect();
    assert_eq!(days, [py::parse_time("2038-12-05"), None], "a day that cannot be read is only missing");
    let factors = save(&db, |s| Factor::select(s, "WHERE analysis_run_id = $1 ORDER BY id", &[&run.id]));
    let seen: Vec<_> = factors.iter().map(|f| (f.evidence_role, f.used_in_scoring, f.strength)).collect();
    use EvidenceRole::Background;
    assert_eq!(seen, [(Background, true, Strength::Weak), (Background, true, Strength::Medium)]);
    assert!(run.p_hat.unwrap() > run.market_mid_prob.unwrap());
}

#[test]
fn a_rerun_reads_the_market_again_and_stops_when_it_is_gone() {
    let db = TestDb::new();
    let mut saved = market("known", "Will the Fed cut by June 2027?");
    save(&db, |s| saved.insert(s));
    let link = |request: &mut AnalysisRequest| request.market_id = Some(saved.id);
    let fresh = Market { yes_bid: Some(0.7), yes_ask: Some(0.72), ..market("known", &saved.title) };
    let run = |records| {
        let id = add_request(&db, &saved.title, link);
        let markets = Arc::new(FakeMarkets { records, ..FakeMarkets::default() });
        Processor { markets, enable_remote_calls: true, ..offline(&db) }.process_request(id);
        id
    };
    let id = run(vec![MarketRecord::from(&fresh)]);
    assert_eq!(finished(&db, id).market_mid_prob, Some(0.71));

    let closed = MarketRecord { status: Some("closed".into()), ..MarketRecord::from(&fresh) };
    for (records, message) in [
        (vec![], "Could not load an open Yes/No market. Check the market ID or URL and retry."),
        (vec![closed], "This market has ended or is no longer active. Choose an open market."),
    ] {
        let failed = request(&db, run(records));
        assert_eq!(failed.status, RequestStatus::Failed);
        assert_eq!(failed.current_stage.as_deref(), Some("market_lookup"));
        assert_eq!(failed.error_message.as_deref(), Some(message));
    }
    assert_eq!(count(&db, "rule_parses"), 1, "a failed lookup must stop before any paid step");
}

#[test]
fn price_samples_are_saved_once() {
    let db = TestDb::new();
    let now = py::now();
    let tokens = |yes: &str| Market {
        yes_token_id: Some(yes.into()),
        no_token_id: Some("2".into()),
        ..market("123", "Will the event happen?")
    };
    let markets =
        Arc::new(FakeMarkets { records: vec![MarketRecord::from(&tokens("1"))], ..FakeMarkets::default() });
    let run = |markets: &Arc<FakeMarkets>| {
        let id = add_request(&db, "123", |request| request.input_type = InputType::MarketId);
        Processor { markets: markets.clone(), enable_remote_calls: true, ..offline(&db) }.process_request(id);
        finished(&db, id);
        let events = events(&db, id);
        events.into_iter().find(|event| event.event_kind == "price_history").unwrap()
    };
    let add = |hours, price| {
        let point = PricePoint { observed_at: now + chrono::Duration::hours(hours), price };
        markets.prices.lock().unwrap().push(point);
    };
    add(0, 0.65);
    assert_eq!(run(&markets).detail_json["points_added"], 2);
    add(1, 0.55);
    assert_eq!(run(&markets).detail_json["points_added"], 2);
    let repeated = run(&markets);
    assert_eq!(repeated.result_mode, ExecutionResultMode::Skipped);
    assert_eq!(count(&db, "market_price_points"), 4);

    let broken =
        Arc::new(FakeMarkets { records: vec![MarketRecord::from(&tokens("404"))], ..FakeMarkets::default() });
    assert_eq!(run(&broken).detail_json["unavailable"], true);
}

#[test]
fn only_trusted_posts_become_sources() {
    let db = TestDb::new();
    let post = |handle: &str, category: &str, tier: &str, confidence: f64, trust: &str| {
        json!({
            "handle": handle,
            "display_name": handle,
            "post_url": format!("https://x.com/{handle}/status/1"),
            "post_timestamp": "2026-12-01T10:00:00Z",
            "account_category": category,
            "trust_tier": tier,
            "trust_confidence": confidence,
            "relevance_reason": "Writes about the Fed.",
            "trust_reason": trust,
            "post_summary": "He says recent data makes the Fed cut rates sooner.",
            "possible_facts": ["Recent data makes the Fed cut rates sooner."],
        })
    };
    let reporter = "Widely followed WSJ Fed reporter with a strong track record on policy signaling.";
    let answer = json!({
        "consensus_label": "bullish",
        "consensus_strength": "strong",
        "narrative_phase": "emerging",
        "summary": "Trusted macro accounts lean toward a June cut.",
        "key_themes": ["fed path"],
        "trusted_accounts_count": 3,
        "broad_posts_sampled": 18,
        "trusted_posts": [
            post("@NickTimiraos", "reporter", "high_trust_social", 0.93, reporter),
            post("RandomMacroGuy", "analyst", "reporter_social", 0.42, "Not strong enough."),
            post("Pundit", "Conservative media personality", "high_trust_social", 0.94, "Influential partisan voice."),
        ],
    });
    let xai = FakeModel::new(move |call| {
        assert_eq!(call.tools.len(), if call.task_name == "social_intelligence" { 2 } else { 0 });
        if call.task_name == "social_intelligence" { Ok(answer.clone()) } else { Err(Error::runtime("no")) }
    });
    let id = add_request(&db, "Will the Fed cut rates by June?", |_| {});
    Processor { xai: Arc::new(xai), ..offline(&db) }.process_request(id);
    finished(&db, id);
    let summary = save(&db, |s| SocialIntelSummary::select(s, "", &[])).remove(0);
    assert_eq!((summary.trusted_accounts_count, summary.broad_posts_sampled), (1, 18));
    let posts = save(&db, |s| Source::select(s, "WHERE source_kind = 'live_social'", &[]));
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].metadata_json["handle"], "NickTimiraos");
    assert_eq!(posts[0].title.as_deref(), Some("@NickTimiraos (@NickTimiraos)"));

    let silent = add_request(&db, "Will the Fed cut rates by June?", |request| {
        request.input_payload = json!({"include_live_x_intelligence": false});
    });
    offline(&db).process_request(silent);
    finished(&db, silent);
    assert_eq!(count(&db, "social_intel_summaries"), 1);
}

#[test]
fn premium_sources_need_a_choice_and_blocked_pages_are_left_out() {
    let db = TestDb::new();
    let premium = SearchSource { source_tier: SourceTier::PremiumNews, ..fed_statement(1) };
    let blocked =
        SearchSource { excerpt: "Access denied. Federal Reserve rates.".into(), ..fed_statement(2) };
    let search = Arc::new(FakeSearch { results: vec![premium, blocked], is_down: false });
    let kinds = |payload: Value| {
        let id = add_request(&db, CLAIM, |request| request.input_payload = payload.clone());
        Processor { search: search.clone(), ..offline(&db) }.process_request(id);
        let run = finished(&db, id);
        let sources = save(&db, |s| Source::select(s, "WHERE analysis_run_id = $1 ORDER BY id", &[&run.id]));
        let reasons = run.quality_reasons.to_string();
        assert!(reasons.contains("retrieval_contamination_rejected"));
        assert_eq!(sources.last().unwrap().exclusion_reason.as_deref(), Some("access_denied"));
        (sources.iter().any(|source| source.source_kind == SourceKind::PremiumNews), run.quality_state)
    };
    assert_eq!(kinds(json!({})), (false, RunQuality::Invalid));
    assert_eq!(kinds(json!({"include_premium": true})), (true, RunQuality::Warning));
}

#[test]
fn the_blind_read_never_changes_or_fails_the_forecast() {
    let db = TestDb::new();
    let mut market = market("1", CLAIM);
    save(&db, |s| market.insert(s));
    let runs = [
        (Ok(vec![0.6, 0.7, 0.7, 0.7, 0.9]), Some(0.72)),
        (Ok(vec![1.0; 5]), Some(0.999)),
        (Ok(vec![0.2, 0.4, 0.6]), Some(0.4)),
        (Ok(vec![0.2, 0.4]), None),
        (Ok(vec![]), None),
        (Err(Error::runtime("provider down")), None),
        (Err(Error::Budget("Run budget exceeded: wall_time_limit".into())), None),
    ];
    let mut headlines = Vec::new();
    for (samples, expected) in runs {
        let is_noted = !matches!(samples, Err(Error::Budget(_))) && expected.is_none();
        let openai = Arc::new(FakeModel::blind(samples));
        let id = add_request(&db, CLAIM, |request| request.market_id = Some(market.id));
        Processor { openai: openai.clone(), search: statements(1), ..offline(&db) }.process_request(id);
        let run = finished(&db, id);
        assert_eq!(run.blind_p_hat, expected);
        let events = events(&db, id);
        assert_eq!(events.iter().any(|e| e.task_name.as_deref() == Some("blind_probability")), is_noted);
        // Its calls come after every step the forecast depends on.
        let tasks = openai.tasks();
        assert_eq!(tasks[tasks.len() - 2..], ["final_brief", "blind_probability"]);
        headlines.push((run.p_hat, run.p_low, run.p_high, run.confidence_label, run.quality_state));
    }
    assert!(headlines.iter().all(|headline| *headline == headlines[0]));
    // The evidence moved the forecast below the market's 41%.
    assert!(headlines[0].0.unwrap() < 0.41);
}

/// Answers from the prompt alone and records every call, like the real clients.
#[derive(Default)]
struct Recorded {
    active: AtomicUsize,
    peak: AtomicUsize,
}

impl ModelClient for Recorded {
    fn provider(&self) -> &str {
        "openai"
    }

    fn model(&self) -> &str {
        "fake"
    }

    fn is_configured(&self) -> bool {
        true
    }

    fn generate(&self, db: &Db, ctx: &RunContext, call: &ModelCall) -> Result<Value> {
        db.with(|s| ledger::enforce_budget(s, ctx, call.task_name))?;
        self.peak.fetch_max(self.active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        let seed = u64::from_str_radix(&py::sha256(call.user_prompt)[..8], 16).unwrap();
        // Uneven delays make replies arrive out of order.
        std::thread::sleep(Duration::from_millis(2 + seed % 7));
        self.active.fetch_sub(1, Ordering::SeqCst);
        let pick = |choices: [&'static str; 2]| choices[seed as usize % 2];
        let answer = match call.task_name {
            "fact_extract" => {
                let fact = |number| {
                    json!({
                        "normalized_fact": format!("Officials gave reason {seed}-{number} against a rate cut."),
                        "exact_quote": format!("reason {number}"),
                        "claim_type": "fact",
                        "directness": "direct",
                    })
                };
                Ok(json!({"facts": (0..5).map(fact).collect::<Vec<_>>()}))
            }
            "fact_verify" => Ok(json!({"verifier_status": pick(["supported", "ambiguous"])})),
            "evidence_role" => Ok(json!({"evidence_role": pick(["outcome", "direct_contradiction"])})),
            "evidence_adjudication" if seed % 5 > 0 => Ok(json!({
                "stance": "no",
                "strength": "medium",
                "evidence_role": "direct_contradiction",
                "used_in_scoring": true,
                "relevance_score": 0.8,
                "reliability_score": 0.9,
                "directional_score": -((seed % 9) as f64) / 10.0,
                "rationale": format!("r{seed}"),
            })),
            _ => Err(Error::provider("ConnectError", "provider down")),
        };
        let record = ModelCallRecord {
            provider: self.provider(),
            model: self.model(),
            task_name: call.task_name,
            prompt_version: call.prompt_version,
            result_mode: if answer.is_ok() {
                ExecutionResultMode::Model
            } else {
                ExecutionResultMode::Failed
            },
            elapsed: Duration::from_millis(1),
            cache_hit: false,
            response: None,
            error: answer.as_ref().err(),
            detail: json!({}),
        };
        db.with(|s| ledger::record_model_call(s, ctx, record))?;
        answer
    }
}

#[test]
fn calls_side_by_side_give_the_same_report_every_time() {
    let db = TestDb::new();
    let report = || {
        let openai = Arc::new(Recorded::default());
        let id = add_request(&db, CLAIM, |_| {});
        Processor { openai: openai.clone(), search: statements(4), ..offline(&db) }.process_request(id);
        let run = finished(&db, id);
        let facts = save(&db, |s| FactClaim::select(s, "WHERE analysis_run_id = $1 ORDER BY id", &[&run.id]));
        let factors = save(&db, |s| Factor::select(s, "WHERE analysis_run_id = $1 ORDER BY id", &[&run.id]));
        assert!(factors.len() >= 20 && factors.iter().any(|factor| factor.used_in_scoring));
        // The first fact of a page counts in full, the others for a quarter.
        let mut groups = BTreeSet::new();
        for (fact, factor) in facts.iter().zip(&factors) {
            let expected = if groups.insert(fact.uniqueness_group.clone()) { 1.0 } else { 0.25 };
            assert_eq!(factor.uniqueness_multiplier, expected);
        }
        assert!(groups.len() < factors.len());
        let rows: Vec<_> = facts
            .into_iter()
            .zip(factors)
            .map(|(fact, factor)| {
                assert_eq!(factor.fact_claim_id, fact.id);
                let text = (fact.normalized_fact, factor.rationale);
                (text, fact.verifier_status, fact.evidence_role, factor.stance, factor.uniqueness_multiplier)
            })
            .collect();
        let mut calls: Vec<_> = events(&db, id)
            .into_iter()
            .map(|event| (event.event_kind, event.task_name, event.result_mode, event.error_class))
            .collect();
        calls.sort();
        assert!(calls.iter().any(|(_, _, mode, _)| *mode == ExecutionResultMode::Failed));
        let peak = openai.peak.load(Ordering::SeqCst);
        assert!((2..=6).contains(&peak), "{peak} calls at once");
        ((run.p_hat, run.p_low, run.p_high, run.quality_state, run.final_summary), rows, calls)
    };
    assert_eq!(report(), report());
}

#[test]
fn a_run_stops_at_its_limit_and_keeps_its_ledger() {
    let db = TestDb::new();
    let id = add_request(&db, CLAIM, |_| {});
    let settings = settings(&[("MAX_RUN_CALLS", "30")]);
    let openai = Arc::new(Recorded::default());
    Processor { openai, settings, search: statements(4), ..offline(&db) }.process_request(id);
    let failed = request(&db, id);
    assert_eq!(failed.status, RequestStatus::Failed);
    assert!(failed.error_message.unwrap().contains("call_limit"));
    let calls = events(&db, id).iter().filter(|event| event.event_kind == "model_call").count();
    // Only calls that had already started can go past the limit.
    assert!((30..=35).contains(&calls), "{calls} calls");
    assert_eq!(count(&db, "published_forecasts"), 0);
}

#[test]
fn progress_is_saved_while_the_models_work() {
    let db = TestDb::new();
    let id = add_request(&db, CLAIM, |_| {});
    let database = db.database.clone();
    let seen = Arc::new(Mutex::new(BTreeSet::new()));
    let stages = seen.clone();
    let openai = FakeModel {
        samples: Some(Ok(vec![])),
        ..FakeModel::new(move |call| {
            let mut s = database.session()?;
            let stage = AnalysisRequest::find(&mut s, id)?.and_then(|request| request.current_stage);
            stages.lock().unwrap().insert((call.task_name.to_string(), stage.unwrap()));
            Err(Error::runtime("no answer"))
        })
    };
    Processor { openai: Arc::new(openai), search: statements(1), ..offline(&db) }.process_request(id);
    finished(&db, id);
    let expected = [
        ("evidence_adjudication", "factor_mapping"),
        ("evidence_role", "evidence_classification"),
        ("fact_extract", "fact_extraction"),
        ("fact_verify", "fact_verification"),
        ("final_brief", "brief_generation"),
        ("rule_parse", "rule_parse"),
    ];
    let expected = expected.map(|(task, stage)| (task.to_string(), stage.to_string()));
    assert_eq!(*seen.lock().unwrap(), BTreeSet::from(expected));
}
