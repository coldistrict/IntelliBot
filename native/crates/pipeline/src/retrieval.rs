//! Gathers the sources: the question itself, the market's rules, X, web search and data feeds.

use std::collections::HashMap;

use ib_core::drafts::SearchSource;
use ib_core::enums::*;
use ib_core::ledger::{self, Event};
use ib_core::ports::SearchClient;
use ib_core::rows::{AnalysisRequest, AnalysisRun, Market, SocialIntelSummary, Source};
use ib_core::{Result, log, progress, py};
use serde_json::{Value, json};

use crate::market::is_set;
use crate::questions::{is_political, legal_parties, news_subject};
use crate::text::{domain, expand, has_any, normalize, pattern, shared, terms};
use crate::topic::{Topic, strings};
use crate::{Evidence, Run, cues};

const SEARCH_LIMIT: usize = 4;
const WIDE_SEARCH_LIMIT: usize = 6;
/// Asked for on top of each limit, to replace the pages that only repeat a market.
const SPARE_RESULTS: usize = 10;
const MAX_SOURCES: usize = 12;

impl Evidence {
    pub fn new(source: Source) -> Self {
        Self { source, possible_facts: Vec::new(), passages: Vec::new() }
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
        let found = search(&*self.processor.search, topic, asked, with_premium);
        let mut results: Vec<_> = found.into_iter().map(|result| ("tavily".to_string(), result)).collect();
        if topic.rules.template_detected == TemplateKey::MacroPolicy {
            self.read_lanes(topic, &mut results)?;
        }
        let sources = results.into_iter().map(|(lane, result)| found_source(run.id, &lane, result)).collect();
        evidence.extend(self.save_sources(sources)?);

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

#[derive(Debug, PartialEq)]
pub struct SearchRequest {
    pub query: String,
    pub max_results: usize,
    pub domains: Vec<String>,
    pub topic: &'static str,
}

/// The best search results. A search that fails is skipped. `asked` is the question in the words
/// of its market, which copies of the market repeat.
pub fn search(
    client: &dyn SearchClient,
    topic: &Topic,
    asked: &str,
    with_premium: bool,
) -> Vec<SearchSource> {
    let is_kept = |result: &SearchSource| {
        (with_premium || result.source_tier != SourceTier::PremiumNews) && !repeats_market(asked, result)
    };
    let mut found: Vec<(f64, SearchSource)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for request in search_requests(topic) {
        let limit = request.max_results + SPARE_RESULTS;
        let results = client.search(&request.query, limit, &request.domains, request.topic);
        let results = results.unwrap_or_else(|error| {
            log(format!("Skipped a web search after an error ({}).", error.class()));
            Vec::new()
        });
        let results = results.into_iter().filter(is_kept);
        for result in results.take(request.max_results) {
            let score = search_relevance(topic, &result);
            match places.get(&result.url) {
                Some(&place) if score > found[place].0 => found[place] = (score, result),
                Some(_) => {}
                None => {
                    places.insert(result.url.clone(), found.len());
                    found.push((score, result));
                }
            }
        }
    }
    let is_other = |result: &SearchSource| {
        !matches!(result.source_tier, SourceTier::OfficialPrimary | SourceTier::OfficialStatement)
    };
    found.sort_by(|(a_score, a), (b_score, b)| {
        b_score
            .total_cmp(a_score)
            .then_with(|| (is_other(a), a.is_paywalled).cmp(&(is_other(b), b.is_paywalled)))
    });
    found.truncate(SEARCH_LIMIT);
    found.into_iter().map(|(_, result)| result).collect()
}

pub fn search_requests(topic: &Topic) -> Vec<SearchRequest> {
    let rules = topic.rules;
    let question = rules.question_text.trim_end_matches('?');
    let official = || strings(&rules.official_domains).take(4).map(str::to_string).collect();
    let request =
        |query: String, max_results, domains, topic| SearchRequest { query, max_results, domains, topic };
    if rules.template_detected == TemplateKey::LegalCase {
        let subject = match legal_parties(&rules.question_text) {
            Some((plaintiff, defendant)) => format!("{} {}", expand(&plaintiff), expand(&defendant)),
            None => expand(question),
        };
        let query = format!("{subject} {}", cues::LEGAL_SEARCH_HINTS.join(" "));
        return vec![
            request(query.clone(), WIDE_SEARCH_LIMIT, vec![], "general"),
            request(format!("{query} docket order filing"), SEARCH_LIMIT, official(), "general"),
        ];
    }
    if is_political(&rules.question_text) {
        let forecasts =
            format!("{question} forecast polls generic ballot Cook Political Report Inside Elections Sabato");
        let latest = format!("{question} latest election forecast polling analysis");
        return vec![
            request(question.to_string(), SEARCH_LIMIT, vec![], "general"),
            request(forecasts, WIDE_SEARCH_LIMIT, vec![], "general"),
            request(latest, SEARCH_LIMIT, vec![], "news"),
        ];
    }
    let (domains, kind) = match rules.template_detected {
        TemplateKey::MacroPolicy => (official(), "news"),
        TemplateKey::OfficialEvent => (official(), "general"),
        _ => (vec![], "general"),
    };
    let as_asked = request(rules.question_text.clone(), SEARCH_LIMIT, domains, kind);
    if !as_asked.domains.is_empty() {
        return vec![as_asked];
    }
    // The words of the question mostly find the market itself. News comes first to win a tie.
    let latest = format!("{} latest news", news_subject(question));
    vec![request(latest, WIDE_SEARCH_LIMIT, vec![], "news"), as_asked]
}

/// A page that shows a prediction market or betting odds, or its own forecast of the same question.
/// Such a number is no evidence about the event. Publishers with a tier of their own are trusted.
pub fn repeats_market(asked: &str, result: &SearchSource) -> bool {
    pattern!(
        PROBABILITY,
        r"(?s)\b(?:probability|chances?|likelihood|odds|forecast)\b.{0,40}\d ?%|\d ?% (?:probability|chance|likelihood|yes)\b"
    );
    if result.source_tier != SourceTier::ReputableNews {
        return false;
    }
    let title = result.title.as_deref().unwrap_or_default().to_lowercase();
    let text = format!("{title}\n{}", result.excerpt.to_lowercase());
    if has_any(&title, cues::MARKET_TITLE) || has_any(&text, cues::MARKET_RULES) {
        return true;
    }
    // A headline rarely is the whole question. If it is, the page must also show a number or a market.
    plain_words(&title).contains(&plain_words(asked))
        && (has_any(&text, cues::MARKET_SIGNS) || PROBABILITY.is_match(&text))
}

/// The words in lower case with a space around each, so that "U.S." equals "US".
fn plain_words(text: &str) -> String {
    let text = text.to_lowercase().replace(['.', '\'', '’'], "");
    let words: Vec<_> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

pub fn search_relevance(topic: &Topic, result: &SearchSource) -> f64 {
    let text = normalize(&[result.title.as_deref(), Some(&result.excerpt), Some(&result.url)]);
    let lowered = expand(&text).to_lowercase();
    let words = terms(&lowered);
    let mut score = shared(&words, &topic.question) as f64 * 0.35;
    score += shared(&words, &topic.yes) as f64 * 0.2;
    score += shared(&words, &topic.no) as f64 * 0.2;
    if !topic.action.is_empty() && lowered.contains(&topic.action) {
        score += 0.35;
    }
    for _ in topic.entities.iter().filter(|entity| !entity.is_empty() && lowered.contains(*entity)) {
        score += 0.65;
    }
    if topic.rules.template_detected == TemplateKey::LegalCase {
        for _ in cues::LEGAL_SEARCH_HINTS.iter().filter(|hint| lowered.contains(*hint)) {
            score += 0.12;
        }
    }
    if matches!(result.source_tier, SourceTier::OfficialPrimary | SourceTier::OfficialStatement) {
        score += 0.1;
    }
    py::round(score, 4)
}
