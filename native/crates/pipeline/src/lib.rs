//! One analysis from the typed question to the published forecast.
//!
//! `Processor` runs the stages in order. Each stage is a method of `Run` in its own file and
//! saves its results before the next one starts, so the app can show them while it works.

mod blind;
mod brief;
mod cues;
mod factors;
mod facts;
mod forecast;
mod market;
mod passages;
mod publish;
mod questions;
mod retrieval;
mod roles;
mod rules;
mod search;
mod social;
#[cfg(test)]
mod tests;
mod text;
mod topic;

use std::sync::Arc;

use ib_core::drafts::Draft;
use ib_core::enums::{Mode, RequestStatus};
use ib_core::ledger::{RunContext, record_fallback};
use ib_core::ports::{
    MarketSource, ModelCall, ModelClient, PageReader, RetrievalLane, SearchClient, WebPage,
};
use ib_core::rows::{
    AnalysisRequest, FactClaim, Factor, Market, Passage, RuleParse, SocialIntelSummary, Source,
};
use ib_core::{Database, Db, Error, Result, Settings, log, progress, py};

use topic::Topic;

pub struct Processor {
    pub database: Arc<Database>,
    pub settings: Arc<Settings>,
    pub openai: Arc<dyn ModelClient>,
    pub xai: Arc<dyn ModelClient>,
    pub search: Arc<dyn SearchClient>,
    pub markets: Arc<dyn MarketSource>,
    pub lanes: Vec<Arc<dyn RetrievalLane>>,
    pub pages: Arc<dyn PageReader>,
    /// Off in tests: the run then uses saved markets and fixed rules only.
    pub enable_remote_calls: bool,
}

/// What the stages of one analysis share.
struct Run<'a> {
    processor: &'a Processor,
    db: Db,
    ctx: RunContext,
}

/// A saved source with the parts that facts are read from.
struct Evidence {
    source: Source,
    /// What its page says, when the search has already read it.
    page: Option<WebPage>,
    possible_facts: Vec<String>,
    passages: Vec<Passage>,
}

/// Everything a finished analysis found out, for the forecast and the texts about it.
struct Findings<'a> {
    rules: &'a RuleParse,
    market: Option<&'a Market>,
    evidence: &'a [Evidence],
    social: Option<&'a SocialIntelSummary>,
    facts: &'a [(FactClaim, &'a Source)],
    /// One for each fact, in the same order.
    factors: &'a [Factor],
}

impl Processor {
    /// Run the whole analysis. A failure is saved on the request, never returned.
    pub fn process_request(&self, request_id: i32) {
        if let Err(error) = self.run(request_id)
            && let Err(problem) = self.save_failure(request_id, &error)
        {
            log(format!("Request {request_id} could not be marked as failed ({}).", problem.class()));
        }
    }

    fn start(&self, request_id: i32) -> Result<Run<'_>> {
        Ok(Run {
            processor: self,
            db: Db::new(self.database.session()?),
            ctx: RunContext::new(Some(request_id), self.settings.clone()),
        })
    }

    fn run(&self, request_id: i32) -> Result<()> {
        let run = self.start(request_id)?;
        let Some(mut request) = run.db.with(|s| AnalysisRequest::find(s, request_id))? else {
            return Ok(());
        };
        let request = &mut request;
        request.progress_json = progress::initial();
        request.status = RequestStatus::Running;
        request.error_message = None;
        request.started_at = Some(py::now());
        request.completed_at = None;
        progress::running(
            request,
            "normalize",
            "Normalizing the request and deciding which pipeline steps are required.",
        );
        run.db.with(|s| {
            request.update(s, &["status", "error_message", "started_at", "completed_at"])?;
            request.update(s, progress::CHANGED)?;
            s.commit()
        })?;
        if request.mode == Mode::Auto && request.input_text == "AUTO_SCAN_TRIGGER" {
            return Err(Error::MarketSelection(
                "Auto-scan was retired. Select a market or enter a claim.".into(),
            ));
        }
        progress::complete(
            request,
            "normalize",
            "Request input normalized and the pipeline is ready to gather context.",
        );
        run.save(request)?;

        let (market, opened) = run.resolve_market(request)?;
        let market = market.as_ref();
        let (rules, query) = run.parse_rules(request, market, opened)?;
        let analysis = run.create_analysis(request, market, &rules)?;
        let mut topic = Topic::new(&rules);
        topic.query = query;
        let (evidence, social) = run.retrieve(request, market, &analysis, &topic)?;
        let mut facts = run.collect_facts(request, &topic, &analysis, &evidence)?;
        run.assign_roles(request, &topic, &mut facts)?;
        let factors = run.map_factors(request, &topic, &analysis, &facts)?;
        let found = Findings {
            rules: &rules,
            market,
            evidence: &evidence,
            social: social.as_ref(),
            facts: &facts,
            factors: &factors,
        };
        let forecast = run.estimate(request, &found)?;

        progress::running(
            request,
            "brief_generation",
            "Writing the editorial brief, recommendation context, and caveats.",
        );
        run.save(request)?;
        let brief = run.write_brief(&found, &forecast)?;
        // The last model step, so its calls cannot use up the limits that the forecast and
        // the brief depend on.
        let blind = run.blind_probability(&found)?;
        run.publish(request, &found, analysis, &forecast, brief, blind)
    }

    fn save_failure(&self, request_id: i32, error: &Error) -> Result<()> {
        let mut s = self.database.session()?;
        let Some(mut request) = AnalysisRequest::find(&mut s, request_id)? else { return Ok(()) };
        let stage = request.current_stage.as_deref().and_then(progress::stage_by_key);
        let stage = stage.map_or("normalize", |stage| stage.key);
        let reason = match error {
            Error::MarketSelection(reason) | Error::Budget(reason) => reason.clone(),
            _ => {
                log(format!("Request {request_id} failed in {stage} ({}).", error.class()));
                progress::INTERNAL_ERROR.into()
            }
        };
        progress::failed(&mut request, stage, &reason);
        request.status = RequestStatus::Failed;
        request.error_message = Some(reason);
        request.completed_at = Some(py::now());
        request.update(&mut s, &["status", "error_message", "completed_at"])?;
        request.update(&mut s, progress::CHANGED)?;
        s.commit()
    }
}

impl Run<'_> {
    /// Save the progress, and with it every row written since the last save.
    fn save(&self, request: &AnalysisRequest) -> Result<()> {
        self.db.with(|s| {
            request.update(s, progress::CHANGED)?;
            s.commit()
        })
    }

    /// Ask a model if it has a key and the input is `worth_asking` about. `None` means that
    /// fixed rules must answer instead, which the ledger then shows.
    fn ask<T: Draft>(
        &self,
        client: &dyn ModelClient,
        call: &ModelCall,
        worth_asking: bool,
    ) -> Result<Option<T>> {
        let mut problem = None;
        if worth_asking && client.is_configured() {
            match call.ask(client, &self.db, &self.ctx) {
                Ok(answer) => return Ok(Some(answer)),
                Err(error) => {
                    log_failure(client, call.task_name, &error);
                    problem = Some(error);
                }
            }
        }
        self.record_fallback(client, call.task_name, problem)?;
        Ok(None)
    }

    fn record_fallback(&self, client: &dyn ModelClient, task: &str, problem: Option<Error>) -> Result<()> {
        self.db
            .with(|s| record_fallback(s, &self.ctx, task, client.provider(), Some(client.model()), problem))
    }
}

fn log_failure(client: &dyn ModelClient, task: &str, error: &Error) {
    log(format!("The {} call for {task} failed ({}).", client.provider(), error.class()));
}

/// Put the lines of `context` into a prompt file.
fn fill(prompt: &str, context: &[String]) -> String {
    py::strip(prompt).replace("{{context}}", &context.join("\n"))
}
