//! Answers to `analyses.*`: lists, reports, the journal, and starting or repeating a run.

use std::sync::{Arc, LazyLock};

use ib_core::enums::*;
use ib_core::rows::{AnalysisRequest, AnalysisRun, JournalEvent, Market, Review};
use ib_core::{Database, Error, Result, Session, fields, progress, py};
use postgres::types::ToSql;
use regex::Regex;
use serde_json::{Value, json};

use crate::dispatch::{Dispatcher, RESET_COLUMNS, reset_to_queue};
use crate::report;
use ib_core::params::Params;

pub struct Analyses {
    pub database: Arc<Database>,
    pub dispatcher: Dispatcher,
}

impl Analyses {
    pub fn call(&self, method: &str, params: &Params) -> Option<Result<Value>> {
        let run = |work: fn(&Self, &mut Session, &Params) -> Result<Value>| {
            Some(self.database.session().and_then(|mut s| work(self, &mut s, params)))
        };
        let report = |build: fn(&mut Session, &AnalysisRequest) -> Result<Value>| {
            Some(self.database.session().and_then(|mut s| {
                let request = find(&mut s, params)?;
                build(&mut s, &request)
            }))
        };
        match method {
            "analyses.list" => run(|_, s, p| list(s, p)),
            "analyses.active_count" => run(|_, s, _| active_count(s)),
            "analyses.get" => report(report::detail),
            "analyses.progress" => report(report::progress),
            "analyses.ledger" => report(report::ledger),
            "analyses.journal" => run(|_, s, p| journal(s, p)),
            "analyses.journal_before" => run(|_, s, p| journal_before(s, p)),
            "analyses.journal_after" => run(|_, s, p| journal_after(s, p)),
            "analyses.review" => run(|_, s, p| review(s, p)),
            "analyses.create" => run(Self::create),
            "analyses.rerun" => run(Self::rerun),
            _ => None,
        }
    }

    fn create(&self, s: &mut Session, p: &Params) -> Result<Value> {
        let input = Submission::read(p)?;
        let market_id = match input.kind {
            InputType::MarketId => {
                Market::select(s, "WHERE polymarket_id = $1", &[&input.text])?.pop().map(|market| market.id)
            }
            // An event address can cover several outcomes. The live lookup picks one, or
            // reports that it cannot. Never guess the first saved market.
            _ => None,
        };
        let now = py::now();
        let mut request = AnalysisRequest {
            id: 0,
            mode: Mode::Manual,
            input_type: input.kind,
            input_text: input.text,
            input_payload: input.payload,
            progress_json: progress::initial(),
            market_id,
            template_requested: input.template,
            template_selected: None,
            status: RequestStatus::Queued,
            current_stage: Some("queued".into()),
            error_message: None,
            started_at: None,
            completed_at: None,
            created_at: now,
            updated_at: now,
        };
        request.insert(s)?;
        self.dispatcher.reserve(request.id);
        s.commit().inspect_err(|_| self.dispatcher.release(request.id))?;
        self.queued(s, &request)
    }

    fn rerun(&self, s: &mut Session, p: &Params) -> Result<Value> {
        let busy = || Error::api(409, "Analysis is already queued or running.");
        let mut request = find(s, p)?;
        if matches!(request.status, RequestStatus::Queued | RequestStatus::Running)
            || !self.dispatcher.reserve(request.id)
        {
            return Err(busy());
        }
        reset_to_queue(&mut request);
        if let Err(error) = request.update(s, RESET_COLUMNS).and_then(|()| s.commit()) {
            self.dispatcher.release(request.id);
            return Err(error);
        }
        self.queued(s, &request)
    }

    /// Start a saved, reserved request and describe it.
    fn queued(&self, s: &mut Session, request: &AnalysisRequest) -> Result<Value> {
        let request = AnalysisRequest::find(s, request.id)?.ok_or_else(missing)?;
        let answer = report::summaries(s, std::slice::from_ref(&request), &Default::default());
        self.dispatcher.start(request.id)?;
        Ok(json!({"request": answer?.remove(0)}))
    }
}

fn missing() -> Error {
    Error::api(404, "Analysis request not found.")
}

fn find(s: &mut Session, p: &Params) -> Result<AnalysisRequest> {
    AnalysisRequest::find(s, p.id("id")?)?.ok_or_else(missing)
}

fn active_count(s: &mut Session) -> Result<Value> {
    let row =
        s.query_one("SELECT count(*) FROM analysis_requests WHERE status IN ('queued', 'running')", &[])?;
    Ok(json!({"count": row.get::<_, i64>(0)}))
}

fn list(s: &mut Session, p: &Params) -> Result<Value> {
    let limit = p.int("limit", 25, 1, 100)?;
    let offset = p.int("offset", 0, 0, i64::MAX)?;
    let polymarket_id = p.text("polymarket_id", 255)?.filter(|id| !id.is_empty());
    let term = p.text("q", 200)?.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
    let template = p.choice("template", TemplateKey::parse)?;
    let state = p.text("state", 20)?;
    let shown: Vec<RequestStatus> = match state.as_deref() {
        None => RequestStatus::ALL.to_vec(),
        Some("active") => vec![RequestStatus::Queued, RequestStatus::Running],
        Some("complete") => vec![RequestStatus::Complete],
        Some("failed") => vec![RequestStatus::Failed],
        Some(_) => return Err(p.invalid("state")),
    };

    const FILTER: &str = "FROM analysis_requests r LEFT JOIN markets m ON m.id = r.market_id \
        WHERE ($1::text IS NULL OR m.polymarket_id = $1) \
        AND ($2::text IS NULL OR r.template_selected::text = $2) \
        AND ($3::text IS NULL OR strpos(lower(r.input_text), $3) > 0 OR strpos(lower(m.title), $3) > 0 \
          OR EXISTS (SELECT 1 FROM analysis_runs a WHERE a.request_id = r.id \
                     AND strpos(lower(a.final_summary), $3) > 0))";
    let template = template.map(TemplateKey::as_str);
    let filter: [&(dyn ToSql + Sync); 3] = [&polymarket_id, &template, &term];
    // Counts cover the search and template, so switching tabs keeps their meaning even when
    // only one page of rows has been loaded.
    let mut counts = serde_json::Map::new();
    let mut total = 0;
    for row in s.query(&format!("SELECT r.status, count(*) {FILTER} GROUP BY r.status"), &filter)? {
        let (status, count): (RequestStatus, i64) = (row.get(0), row.get(1));
        counts.insert(status.as_str().into(), count.into());
        if shown.contains(&status) {
            total += count;
        }
    }
    let shown: Vec<&str> = shown.into_iter().map(RequestStatus::as_str).collect();
    let mut params = filter.to_vec();
    params.extend([&shown as &(dyn ToSql + Sync), &limit, &offset]);
    let requests = AnalysisRequest::select(
        s,
        &format!(
            "WHERE id IN (SELECT r.id {FILTER}) AND status::text = ANY($4) \
             ORDER BY created_at DESC, id DESC LIMIT $5 OFFSET $6"
        ),
        &params,
    )?;
    let runs = report::current_runs(s, &requests)?;
    Ok(json!({"items": report::summaries(s, &requests, &runs)?, "total": total, "status_counts": counts}))
}

// MARK: Journal and reviews

fn run_for_journal(s: &mut Session, p: &Params) -> Result<(AnalysisRequest, AnalysisRun)> {
    let request = find(s, p)?;
    let run = report::current_run(s, &request)?
        .ok_or_else(|| Error::api(409, "Analysis run has not started yet."))?;
    Ok((request, run))
}

fn journal(s: &mut Session, p: &Params) -> Result<Value> {
    let (_, run) = run_for_journal(s, p)?;
    let events = JournalEvent::select(s, "WHERE analysis_run_id = $1 ORDER BY created_at, id", &[&run.id])?;
    let events: Vec<_> = events.iter().map(|event| event.json(fields::JOURNAL_EVENT)).collect();
    Ok(json!({"events": events}))
}

fn add_event(
    s: &mut Session,
    run: &AnalysisRun,
    event_type: JournalEventType,
    payload: Value,
) -> Result<Value> {
    let mut event = JournalEvent {
        id: 0,
        analysis_run_id: run.id,
        event_type,
        payload_json: payload,
        created_at: py::now(),
    };
    event.insert(s)?;
    s.commit()?;
    Ok(event.json(fields::JOURNAL_EVENT).into())
}

fn journal_before(s: &mut Session, p: &Params) -> Result<Value> {
    let payload = json!({
        "prior_probability": p.fraction("prior_probability")?.ok_or_else(|| p.invalid("prior_probability"))?,
        "intended_action": p.one_of("intended_action", &["yes", "no", "no_bet"])?,
        "entry_threshold": p.fraction("entry_threshold")?,
    });
    let (_, run) = run_for_journal(s, p)?;
    add_event(s, &run, JournalEventType::Before, payload)
}

fn journal_after(s: &mut Session, p: &Params) -> Result<Value> {
    let rationale = p.text("rationale", 4000)?.filter(|text| !text.is_empty());
    let payload = json!({
        "decision": p.one_of("decision", &["yes", "no", "no_bet"])?,
        "conviction": p.required_int("conviction", 1, 5)?,
        "rationale": rationale.ok_or_else(|| p.invalid("rationale"))?,
        "what_changed": p.text("what_changed", 4000)?.ok_or_else(|| p.invalid("what_changed"))?,
    });
    let (request, run) = run_for_journal(s, p)?;
    let published = s.query("SELECT 1 FROM published_forecasts WHERE analysis_run_id = $1", &[&run.id])?;
    if request.status != RequestStatus::Complete || published.is_empty() {
        return Err(Error::api(409, "A published forecast is required first."));
    }
    add_event(s, &run, JournalEventType::After, payload)
}

fn review(s: &mut Session, p: &Params) -> Result<Value> {
    let decision = p.choice("decision", ReviewDecision::parse)?.ok_or_else(|| p.invalid("decision"))?;
    let note = p.text("note", usize::MAX)?;
    let request = find(s, p)?;
    if request.status != RequestStatus::Complete {
        return Err(Error::api(409, "Analysis must be complete before it can be reviewed."));
    }
    let run = report::current_run(s, &request)?
        .ok_or_else(|| Error::api(409, "Analysis has not produced a run yet, so it cannot be reviewed."))?;
    let mut review = Review { id: 0, analysis_run_id: run.id, decision, note, created_at: py::now() };
    review.insert(s)?;
    s.commit()?;
    Ok(review.json(fields::REVIEW).into())
}

// MARK: New analysis

struct Submission {
    kind: InputType,
    text: String,
    template: Option<TemplateKey>,
    payload: Value,
}

impl Submission {
    fn read(p: &Params) -> Result<Self> {
        static MARKET_ID: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9_-]{1,255}$").expect("a valid pattern"));
        let trimmed = |name: &str| -> Result<Option<String>> {
            Ok(p.text(name, usize::MAX)?.map(|text| text.trim().to_string()))
        };
        let market_id = |name: &str| {
            let id = trimmed(name)?;
            if id.as_ref().is_some_and(|id| !MARKET_ID.is_match(id)) { Err(p.invalid(name)) } else { Ok(id) }
        };
        let invalid = |text: &str| Error::api(422, text);

        let address = trimmed("polymarket_url")?
            .map(|text| {
                url::Url::parse(&text).map_err(|_| invalid("Use a full Polymarket event or market URL."))
            })
            .transpose()?;
        let polymarket_id = market_id("polymarket_market_id")?;
        let claim = trimmed("custom_claim")?;
        if claim.as_ref().is_some_and(|claim| !(5..=500).contains(&py::len(claim))) {
            return Err(invalid("A claim needs 5 to 500 characters."));
        }
        let confirmed = market_id("confirmed_polymarket_market_id")?;
        let skip_lookup = p.flag("skip_market_lookup")?.unwrap_or(false);
        let template = p.choice("template_requested", TemplateKey::parse)?;

        if [address.is_some(), polymarket_id.is_some(), claim.is_some()]
            .iter()
            .filter(|&&given| given)
            .count()
            != 1
        {
            return Err(invalid(
                "Provide exactly one of polymarket_url, polymarket_market_id, or custom_claim.",
            ));
        }
        if let Some(address) = &address {
            let known = matches!(address.host_str(), Some("polymarket.com" | "www.polymarket.com"));
            let web = matches!(address.scheme(), "http" | "https");
            if !known || !web || address.path().trim_matches('/').is_empty() {
                return Err(invalid("Use a full Polymarket event or market URL."));
            }
        }
        if (confirmed.is_some() || skip_lookup) && claim.is_none() {
            return Err(invalid("Only custom claims support market linking options."));
        }
        if confirmed.is_some() && skip_lookup {
            return Err(invalid("Choose a market or skip linking, not both."));
        }
        let address = address.map(String::from);
        let payload = json!({
            "polymarket_url": address,
            "polymarket_market_id": polymarket_id,
            "market_title": trimmed("market_title")?,
            "custom_claim": claim,
            "deadline_text": trimmed("deadline_text")?,
            "include_premium": p.flag("include_premium")?.unwrap_or(false),
            "skip_market_lookup": skip_lookup,
            "include_live_x_intelligence": p.flag("include_live_x_intelligence")?,
            "confirmed_polymarket_market_id": confirmed,
        });
        let kind = if address.is_some() {
            InputType::MarketUrl
        } else if polymarket_id.is_some() {
            InputType::MarketId
        } else {
            InputType::CustomClaim
        };
        let text = address.or(polymarket_id).or(claim).unwrap_or_default();
        Ok(Self { kind, text, template, payload })
    }
}
