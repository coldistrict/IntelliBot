//! Gathers the sources: the question itself, the market's rules, X, web search and data feeds.

use ib_core::drafts::SearchSource;
use ib_core::enums::*;
use ib_core::ledger::{self, Event};
use ib_core::rows::{AnalysisRequest, AnalysisRun, Market, SocialIntelSummary, Source};
use ib_core::{Result, progress, py};
use serde_json::{Value, json};

use crate::market::is_set;
use crate::text::domain;
use crate::topic::Topic;
use crate::{Evidence, Run};

/// Room for the claim, its market, six posts from X, six web pages and a data feed.
const MAX_SOURCES: usize = 15;

impl Evidence {
    pub fn new(source: Source) -> Self {
        Self { source, page: None, possible_facts: Vec::new(), passages: Vec::new() }
    }
}

/// A source with the given text and nothing else known about it.
pub fn blank_source(
    run_id: i32,
    kind: SourceKind,
    tier: SourceTier,
    lane: &str,
    excerpt: &str,
    metadata: Value,
) -> Source {
    let now = py::now();
    Source {
        id: 0,
        analysis_run_id: run_id,
        url: None,
        domain: None,
        title: None,
        source_kind: kind,
        source_tier: tier,
        published_at: None,
        fetched_at: now,
        content_hash: py::sha256(excerpt),
        excerpt: excerpt.into(),
        canonical_url: None,
        is_paywalled: false,
        metadata_json: metadata,
        lane: lane.into(),
        exclusion_reason: None,
        created_at: now,
    }
}

impl Run<'_> {
    pub fn retrieve(
        &self,
        request: &mut AnalysisRequest,
        market: Option<&Market>,
        run: &AnalysisRun,
        topic: &Topic,
    ) -> Result<(Vec<Evidence>, Option<SocialIntelSummary>)> {
        progress::running(request, "retrieval", "Searching official, news, and supporting source lanes.");
        self.save(request)?;

        let mut sources = Vec::new();
        if request.input_type == InputType::CustomClaim {
            let metadata = json!({"input_context_only": true});
            let (kind, tier) = (SourceKind::ManualInput, SourceTier::GenericSocial);
            let source = blank_source(run.id, kind, tier, "manual", &request.input_text, metadata);
            sources.push(Source { title: Some("Manual claim input".into()), ..source });
        }
        if let Some(market) = market {
            let parts = [market.rules_text.as_deref(), market.description.as_deref()];
            let parts: Vec<_> = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect();
            if !parts.is_empty() {
                let metadata = json!({"market_source": true});
                let (kind, tier) = (SourceKind::ManualInput, SourceTier::OfficialStatement);
                sources.push(Source {
                    url: market.url.clone(),
                    canonical_url: market.url.clone(),
                    domain: domain(market.url.as_deref()),
                    title: Some(format!("Market context: {}", market.title)),
                    ..blank_source(run.id, kind, tier, "market", &parts.join("\n"), metadata)
                });
            }
        }
        let mut evidence = self.save_sources(sources)?;

        let mut social = None;
        if wants_social(request, topic) {
            let (summary, posts) = self.read_social(request, topic, run)?;
            social = Some(summary);
            evidence.extend(posts);
        } else {
            progress::skipped(
                request,
                "social_intelligence",
                "Live X intelligence was not requested for this run.",
            );
            self.save(request)?;
        }

        let asked = market.map_or(&topic.rules.question_text, |market| &market.title);
        let with_premium = is_set(&request.input_payload["include_premium"]);
        let found = self.search_web(topic, asked, with_premium)?;
        let (mut results, mut pages) = (Vec::new(), Vec::new());
        for (result, page) in found {
            results.push(("tavily".to_string(), result));
            pages.push(page);
        }
        if topic.rules.template_detected == TemplateKey::MacroPolicy {
            self.read_lanes(topic, &mut results)?;
        }
        let sources = results.into_iter().map(|(lane, result)| found_source(run.id, &lane, result)).collect();
        let mut found = self.save_sources(sources)?;
        found.iter_mut().zip(pages).for_each(|(item, page)| item.page = page);
        evidence.extend(found);

        evidence.truncate(MAX_SOURCES);
        let evidence = self.ground(request, topic, run, evidence)?;
        progress::complete(request, "retrieval", &retrieval_note(&evidence));
        self.save(request)?;
        Ok((evidence, social))
    }

    fn save_sources(&self, mut sources: Vec<Source>) -> Result<Vec<Evidence>> {
        self.db.with(|s| sources.iter_mut().try_for_each(|source| source.insert(s)))?;
        Ok(sources.into_iter().map(Evidence::new).collect())
    }

    /// Dedicated data feeds. One that fails is noted in the ledger and left out.
    fn read_lanes(&self, topic: &Topic, results: &mut Vec<(String, SearchSource)>) -> Result<()> {
        for lane in &self.processor.lanes {
            let found = lane.retrieve(topic.rules);
            let (mode, error_class, detail) = match &found {
                Ok(sources) if sources.is_empty() => {
                    (ExecutionResultMode::Skipped, None, json!({"source_count": 0}))
                }
                Ok(sources) => (ExecutionResultMode::Model, None, json!({"source_count": sources.len()})),
                Err(error) => (ExecutionResultMode::Failed, Some(error.class()), json!({})),
            };
            let name = Some(lane.name());
            let event = Event::new("retrieval", "retrieval_lane", mode);
            let event = Event { provider: name, task_name: name, error_class, detail, ..event };
            self.db.with(|s| ledger::record(s, &self.ctx, event))?;
            results.extend(found.into_iter().flatten().map(|source| (lane.name().to_string(), source)));
        }
        Ok(())
    }
}

fn wants_social(request: &AnalysisRequest, topic: &Topic) -> bool {
    if request.mode != Mode::Manual {
        return false;
    }
    match &request.input_payload["include_live_x_intelligence"] {
        Value::Null => topic.rules.template_detected != TemplateKey::OfficialEvent,
        choice => is_set(choice),
    }
}

fn found_source(run_id: i32, lane: &str, result: SearchSource) -> Source {
    let kind = match result.source_tier {
        SourceTier::OfficialPrimary | SourceTier::OfficialStatement => SourceKind::Official,
        SourceTier::PremiumNews => SourceKind::PremiumNews,
        _ => SourceKind::News,
    };
    let host = result.domain.filter(|host| !host.is_empty()).or_else(|| domain(Some(&result.url)));
    Source {
        canonical_url: Some(result.url.clone()),
        url: Some(result.url),
        domain: host,
        title: result.title,
        published_at: result.published_at,
        is_paywalled: result.is_paywalled,
        ..blank_source(run_id, kind, result.source_tier, lane, &result.excerpt, result.metadata_json)
    }
}

fn retrieval_note(evidence: &[Evidence]) -> String {
    let count = |kinds: &[SourceKind]| {
        evidence.iter().filter(|item| kinds.contains(&item.source.source_kind)).count()
    };
    format!(
        "Collected {} source(s): {} official, {} news, {} premium, {} social. \
         Grounded them into {} ranked passage(s) for extraction.",
        evidence.len(),
        count(&[SourceKind::Official]),
        count(&[SourceKind::News]),
        count(&[SourceKind::PremiumNews]),
        count(&[SourceKind::LiveSocial, SourceKind::ManualSocial]),
        evidence.iter().map(|item| item.passages.len()).sum::<usize>()
    )
}
