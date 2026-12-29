//! Web search: what is asked, which pages only repeat the market and which ones get a place.

use std::collections::BTreeSet;
use std::time::Instant;

use chrono::{DateTime, Utc};
use ib_core::drafts::SearchSource;
use ib_core::enums::{ExecutionResultMode, SourceTier, TemplateKey};
use ib_core::ledger::{self, Event};
use ib_core::ports::SearchClient;
use ib_core::{Result, log, py};
use serde_json::json;

use crate::factors::hours_since;
use crate::questions::{entity_names, is_political, legal_parties, news_subject};
use crate::text::{MONTHS, Terms, domain, expand, expand_lower, has_any, normalize, pattern, shared, terms};
use crate::topic::{Topic, strings};
use crate::{Run, cues};

/// How many web pages a run reads. Most are recent news. What one kind leaves free, the other fills.
const WEB_PLACES: usize = 6;
const NEWS_PLACES: usize = 4;
/// For one site, as long as other sites have something.
const SITE_PLACES: usize = 2;
/// The most that Tavily returns. Copies of a market can fill the first ten.
const MAX_RESULTS: usize = 20;
/// How far down the other searches count.
const OTHER_RESULTS: usize = 6;

#[derive(Debug, PartialEq)]
pub struct SearchRequest {
    pub query: String,
    pub domains: Vec<String>,
    pub topic: &'static str,
}

impl SearchRequest {
    fn is_news(&self) -> bool {
        self.topic == "news" && self.domains.is_empty()
    }
}

/// What became of one search, for the ledger.
#[derive(Debug)]
pub struct Searched {
    pub request: SearchRequest,
    pub found: usize,
    /// The site of every page that only repeats the market.
    pub rejected: Vec<String>,
    pub kept: usize,
    pub error: Option<&'static str>,
    pub latency_ms: i32,
}

impl Searched {
    pub fn event(&self) -> Event<'_> {
        let mode = match self {
            Self { error: Some(_), .. } => ExecutionResultMode::Failed,
            Self { found: 0, .. } => ExecutionResultMode::Skipped,
            _ => ExecutionResultMode::Model,
        };
        let SearchRequest { query, domains, topic } = &self.request;
        Event {
            provider: Some("tavily"),
            task_name: Some("web_search"),
            latency_ms: self.latency_ms,
            error_class: self.error,
            detail: json!({
                "query": query,
                "topic": topic,
                "only_sites": (!domains.is_empty()).then_some(domains),
                "found": self.found,
                "rejected": self.rejected.len(),
                "rejected_sites": self.rejected.iter().collect::<BTreeSet<_>>(),
                "kept": self.kept,
            }),
            ..Event::new("retrieval", "web_search", mode)
        }
    }
}

impl Run<'_> {
    pub fn search_web(&self, topic: &Topic, asked: &str, with_premium: bool) -> Result<Vec<SearchSource>> {
        let (kept, searches) = search(&*self.processor.search, topic, asked, with_premium);
        self.db.with(|s| searches.iter().try_for_each(|one| ledger::record(s, &self.ctx, one.event())))?;
        Ok(kept)
    }
}

/// The pages that get a place, and what each search found. One that fails is left out. `asked` is
/// the question in the words of its market, which copies of the market repeat.
pub fn search(
    client: &dyn SearchClient,
    topic: &Topic,
    asked: &str,
    with_premium: bool,
) -> (Vec<SearchSource>, Vec<Searched>) {
    let (now, wanted, names) = (py::now(), terms(&expand(&topic.query)), names(topic));
    let mut searches: Vec<Searched> = Vec::new();
    // Each page with its score and the search that found it.
    let (mut news, mut others) = (Vec::new(), Vec::new());
    let requests = search_requests(topic);
    // Official sites, courts and election forecasters, which some questions also search, need room.
    let news_places = if requests.len() > 2 { WEB_PLACES / 2 } else { NEWS_PLACES };
    for request in requests {
        let start = Instant::now();
        let answer = client.search(&request.query, MAX_RESULTS, &request.domains, request.topic);
        let error = answer.as_ref().err().map(|error| error.class());
        if let Some(class) = error {
            log(format!("Skipped a web search after an error ({class})."));
        }
        let results = answer.unwrap_or_default();
        let (index, found, is_news) = (searches.len(), results.len(), request.is_news());
        let (copies, results): (Vec<_>, Vec<_>) =
            results.into_iter().partition(|result| repeats_market(asked, result));
        let results =
            results.into_iter().filter(|r| with_premium || r.source_tier != SourceTier::PremiumNews);
        if is_news {
            news.extend(results.filter_map(|r| Some((news_relevance(&wanted, &names, &r, now)?, index, r))));
        } else {
            others.extend(results.take(OTHER_RESULTS).map(|r| (search_relevance(topic, &r), index, r)));
        }
        searches.push(Searched {
            request,
            found,
            rejected: copies.iter().map(site).collect(),
            kept: 0,
            error,
            latency_ms: start.elapsed().as_millis() as i32,
        });
    }
    let is_other = |result: &SearchSource| {
        !matches!(result.source_tier, SourceTier::OfficialPrimary | SourceTier::OfficialStatement)
    };
    for pages in [&mut news, &mut others] {
        pages.sort_by(|(a_score, _, a), (b_score, _, b)| {
            b_score
                .total_cmp(a_score)
                .then_with(|| (is_other(a), a.is_paywalled).cmp(&(is_other(b), b.is_paywalled)))
        });
    }

    let mut kept: Vec<SearchSource> = Vec::new();
    for (pages, places, per_site) in [
        (&news, news_places, SITE_PLACES),
        (&others, WEB_PLACES, SITE_PLACES),
        (&news, WEB_PLACES, SITE_PLACES),
        (&others, WEB_PLACES, WEB_PLACES),
        (&news, WEB_PLACES, WEB_PLACES),
    ] {
        for (_, index, page) in pages {
            if kept.len() == places {
                break;
            }
            // Agencies sell one story to many sites.
            let is_known = |other: &SearchSource| {
                other.url == page.url || page.title.is_some() && other.title == page.title
            };
            let same_site = kept.iter().filter(|other| site(other) == site(page)).count();
            if same_site < per_site && !kept.iter().any(is_known) {
                kept.push(page.clone());
                searches[*index].kept += 1;
            }
        }
    }
    (kept, searches)
}

fn site(result: &SearchSource) -> String {
    let host = result.domain.clone().or_else(|| domain(Some(&result.url))).unwrap_or_default();
    host.trim_start_matches("www.").to_string()
}

/// Every question asks for recent news and for pages of any age. Some have a third search.
pub fn search_requests(topic: &Topic) -> Vec<SearchRequest> {
    let (rules, query) = (topic.rules, &*topic.query);
    let request = |query: &str, domains, topic| SearchRequest { query: query.to_string(), domains, topic };
    let official: Vec<_> = strings(&rules.official_domains).take(4).map(str::to_string).collect();
    let mut requests = vec![request(query, vec![], "news")];
    if rules.template_detected == TemplateKey::LegalCase {
        let subject = match legal_parties(&rules.question_text) {
            Some((plaintiff, defendant)) => format!("{} {}", expand(&plaintiff), expand(&defendant)),
            None => expand(query),
        };
        let query = format!("{subject} {}", cues::LEGAL_SEARCH_HINTS.join(" "));
        requests.push(request(&query, vec![], "general"));
        requests.push(request(&format!("{query} docket order filing"), official, "general"));
        return requests;
    }
    if is_political(&rules.question_text) {
        let names = if has_any(&rules.question_text.to_lowercase(), cues::US_POLITICS) {
            "generic ballot Cook Political Report Inside Elections Sabato"
        } else {
            "election"
        };
        requests.push(request(&format!("{query} forecast polls {names}"), vec![], "general"));
    } else if !official.is_empty() {
        match rules.template_detected {
            TemplateKey::MacroPolicy => requests.push(request(query, official, "news")),
            TemplateKey::OfficialEvent => requests.push(request(query, official, "general")),
            _ => {}
        }
    }
    requests.push(request(query, vec![], "general"));
    requests
}

/// A page that shows the question's market or its odds, or somebody's forecast of the question.
/// Such a number is no evidence about the event. Publishers with a tier of their own are trusted.
pub fn repeats_market(asked: &str, result: &SearchSource) -> bool {
    if result.source_tier != SourceTier::ReputableNews {
        return false;
    }
    pattern!(PRICE, r"\b(?:odds|betting|prediction[ -]markets?|polymarket|kalshi)\b|/predictions?/");
    // A headline hardly ever asks about an exact date, and never leaves the date open.
    pattern!(
        DATED_QUESTION,
        &format!(
            r"\b(?:by|before|through|until)\s*(?:the\s+)?(?:end\s+of\s+)?(?:(?:\.{{3}}|…|_{{2,}})\s*[?:]|(?:{MONTHS})\s+(?:\d{{1,2}}(?:,?\s+20\d{{2}})?|20\d{{2}})\s*\?)|\bend\s+of\s+(?:{MONTHS})(?:\s+20\d{{2}})?\s*\?"
        )
    );
    let asks_about = |found: regex::Match| asked.to_lowercase().contains(found.as_str());
    let title = result.title.as_deref().unwrap_or_default().to_lowercase();
    let url = result.url.to_lowercase();
    let path = url.split(['?', '#']).next().and_then(|url| url.splitn(4, '/').nth(3));
    let path = format!("/{}", path.unwrap_or_default());
    PRICE.find_iter(&title).chain(PRICE.find_iter(&path)).any(|found| !asks_about(found))
        || DATED_QUESTION.is_match(&title)
        || asks_again(asked, &title)
        || asks_again(asked, &path)
        || has_any(&result.excerpt.to_lowercase(), cues::MARKET_RULES)
}

/// Whether a title or an address is the question itself, perhaps with another date or without one.
/// It then has nearly all words of the question in the same form. A headline about the event has a
/// form of its own: "Carlsen wins" and "Trump will resign", not "Will Carlsen win".
fn asks_again(asked: &str, page: &str) -> bool {
    pattern!(
        DEADLINE,
        &format!(
            r"\b(?:by|before|through|until)[\s-]*(?:the\s+)?(?:end\s+of\s+)?(?:\.{{3}}|…|_{{2,}}|ptptpt|(?:{MONTHS}|q[1-4]|20\d{{2}})\b)"
        )
    );
    let asked = asked.to_lowercase();
    let (wanted, given) = (undated_words(&asked), undated_words(page));
    let repeated = wanted.iter().filter(|word| given.contains(word)).count();
    let [first, second, ..] = &wanted[..] else { return false };
    if repeated * 5 < wanted.len() * 4 {
        return false;
    }
    if cues::QUESTION_WORDS.contains(&first.as_str()) {
        let place = |word| given.iter().position(|other| other == word);
        place(first).zip(place(second)).is_some_and(|(first, second)| first < second)
    } else if DEADLINE.is_match(&asked) {
        DEADLINE.is_match(page)
    } else {
        page.contains('?')
    }
}

/// The words of a lower-case text without dates, so that "U.S." equals "us" and "47,500" "47500".
fn undated_words(text: &str) -> Vec<String> {
    pattern!(
        DATE,
        &format!(
            r"\b20\d{{2}}\s\d{{1,2}}\s\d{{1,2}}\b|\b(?:{MONTHS})\b(?:\s\d{{1,2}}\b)?|\b20\d{{2}}\b|ptptpt"
        )
    );
    let text = text.replace(['.', ',', '\'', '’'], "");
    let text: String = text.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let text = DATE.replace_all(&text, " ");
    // "US x Iran" is how Polymarket writes two sides.
    let is_word = |word: &&str| word.chars().count() > 1 && *word != "the";
    text.split_whitespace().filter(is_word).map(str::to_string).collect()
}

/// The words of the names in the search and in the question, in lower case.
fn names(topic: &Topic) -> Vec<String> {
    let names = entity_names(&format!("{}. {}", topic.query, news_subject(&topic.rules.question_text)));
    names.join(" ").to_lowercase().split(' ').filter(|name| !name.is_empty()).map(str::to_string).collect()
}

/// How well a news story fits the search, and how new it is. `None` when it has no word of the search,
/// or none of the names.
fn news_relevance(
    wanted: &Terms,
    names: &[String],
    result: &SearchSource,
    now: DateTime<Utc>,
) -> Option<f64> {
    let text = expand_lower(&normalize(&[result.title.as_deref(), Some(&result.excerpt)]));
    let repeated = shared(&terms(&text), wanted);
    if repeated == 0 || !names.is_empty() && !names.iter().any(|name| text.contains(name)) {
        return None;
    }
    // A story of today counts as much as one with every word. After a week it is half of that.
    let weeks = result.published_at.map(|time| hours_since(time, now) / (24.0 * 7.0));
    Some(repeated as f64 / wanted.len() as f64 + weeks.map_or(0.0, |weeks| 1.0 / (1.0 + weeks)))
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
