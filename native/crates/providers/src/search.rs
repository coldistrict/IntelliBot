//! Web search through Tavily, and official economic data from FRED.

use chrono::{DateTime, Utc};
use ib_core::drafts::SearchSource;
use ib_core::enums::SourceTier;
use ib_core::ports::{RetrievalLane, SearchClient};
use ib_core::rows::RuleParse;
use ib_core::settings::Secret;
use ib_core::{Result, Settings, py};
use serde_json::{Value, json};

use crate::http::Http;
use crate::values::{first_of, text};

pub struct Tavily {
    http: Http,
    base_url: String,
    key: Option<Secret>,
}

impl Tavily {
    pub fn new(settings: &Settings, enabled: bool) -> Self {
        Self {
            http: Http::new(20.0),
            base_url: settings.tavily_base_url.clone(),
            key: settings.tavily_api_key.clone().filter(|_| enabled),
        }
    }
}

impl SearchClient for Tavily {
    fn search(
        &self,
        query: &str,
        max_results: usize,
        domains: &[String],
        topic: &str,
    ) -> Result<Vec<SearchSource>> {
        let Some(key) = &self.key else { return Ok(Vec::new()) };
        let mut body = json!({
            "query": query,
            "topic": topic,
            "max_results": max_results,
            "include_domains": domains,
            "exclude_domains": MARKET_SITES,
            "include_answer": false,
            "search_depth": "advanced",
            // General searches omit dates unless asked. Without one, an old article is
            // weighted by when it was fetched.
            "include_published_date": true,
        });
        // Without a limit, news about a long story is mostly months old.
        if topic == "news" && domains.is_empty() {
            body["time_range"] = "month".into();
        }
        let found =
            self.http.post(&format!("{}/search", self.base_url), Some(key), &body)?.success()?.json()?;
        let results = found["results"].as_array().into_iter().flatten().take(max_results);
        Ok(results.filter_map(search_source).collect())
    }
}

fn search_source(item: &Value) -> Option<SearchSource> {
    let url = item["url"].as_str().filter(|url| !url.is_empty())?;
    let excerpt = first_of(item, &["content", "raw_content", "snippet"]).as_str()?;
    let optional = |name: &str| item[name].as_str().map(str::to_string);
    Some(SearchSource {
        url: url.to_string(),
        title: optional("title"),
        excerpt: excerpt.to_string(),
        domain: optional("domain"),
        published_at: item["published_date"].as_str().and_then(published),
        source_tier: source_tier(url),
        is_paywalled: is_paywalled(url),
        metadata_json: json!({"score": item["score"], "favicon": item["favicon"]}),
    })
}

/// An ISO date, or one such as "Tue, 11 Mar 2025 17:00:00 GMT", which Tavily also sends.
fn published(text: &str) -> Option<DateTime<Utc>> {
    py::parse_time(text).or_else(|| Some(DateTime::parse_from_rfc2822(text).ok()?.to_utc()))
}

fn host(url: &str) -> String {
    let host = if url.contains("://") { url.split('/').nth(2).unwrap_or_default() } else { url };
    // "www.bls.gov." is the same site as "www.bls.gov".
    host.trim_end_matches('.').to_lowercase()
}

/// Sites that show prediction markets, betting odds or their own forecasts of the same questions.
/// Leaving them out makes room for reporting. The pipeline recognizes the many others by their text.
const MARKET_SITES: &[&str] = &[
    "polymarket.com",
    "kalshi.com",
    "predictit.org",
    "manifold.markets",
    "metaculus.com",
    "smarkets.com",
    "betfair.com",
    "oddschecker.com",
    "electionbettingodds.com",
    "lines.com",
    "futuresearch.ai",
    "wyldmarkets.com",
    "predictioncircle.com",
    "alphio.ai",
    "probly.com",
];
const PAYWALLED: &[&str] = &["wsj.com", "nytimes.com", "ft.com"];
const CENTRAL_BANKS: &[&str] =
    &["federalreserve.gov", "banrep.gov.co", "ecb.europa.eu", "bankofengland.co.uk"];
const EXPERTS: &[&str] = &[
    "centerforpolitics.org",
    "cookpolitical.com",
    "electiongraphs.com",
    "fivethirtyeight.com",
    "insideelections.com",
    "natesilver.net",
    "scotusblog.com",
    "split-ticket.org",
    "lawfaremedia.org",
    "brookings.edu",
    "piie.com",
    "cfr.org",
];

fn source_tier(url: &str) -> SourceTier {
    let host = host(url);
    let any = |names: &[&str]| names.iter().any(|name| host.contains(name));
    if host.ends_with(".gov") || host.ends_with(".mil") || host.contains(".gov.") || any(CENTRAL_BANKS) {
        SourceTier::OfficialPrimary
    } else if any(PAYWALLED) {
        SourceTier::PremiumNews
    } else if any(EXPERTS) {
        SourceTier::ExpertAnalysis
    } else {
        SourceTier::ReputableNews
    }
}

fn is_paywalled(url: &str) -> bool {
    let host = host(url);
    PAYWALLED.iter().any(|name| host.contains(name))
}

pub struct Fred {
    http: Http,
    base_url: String,
    key: Option<Secret>,
}

impl Fred {
    pub fn new(settings: &Settings, enabled: bool) -> Self {
        Self {
            http: Http::new(20.0),
            base_url: settings.fred_base_url.trim_end_matches('/').to_string(),
            key: settings.fred_api_key.clone().filter(|_| enabled),
        }
    }
}

fn series(claim: &str) -> (&'static str, &'static str) {
    let claim = claim.to_lowercase();
    let any = |terms: &[&str]| terms.iter().any(|term| claim.contains(term));
    if any(&["inflation", "cpi", "prices"]) {
        ("CPIAUCSL", "Consumer Price Index for All Urban Consumers")
    } else if any(&["unemployment", "jobs", "labor"]) {
        ("UNRATE", "Unemployment Rate")
    } else {
        ("FEDFUNDS", "Effective Federal Funds Rate")
    }
}

impl RetrievalLane for Fred {
    fn name(&self) -> &str {
        "fred"
    }

    fn retrieve(&self, rule_parse: &RuleParse) -> Result<Vec<SearchSource>> {
        let Some(key) = &self.key else { return Ok(Vec::new()) };
        let (id, title) = series(&rule_parse.question_text);
        let query = [
            ("series_id", id.to_string()),
            ("api_key", key.expose().to_string()),
            ("file_type", "json".to_string()),
            ("sort_order", "desc".to_string()),
            ("limit", "3".to_string()),
        ];
        let url = format!("{}/series/observations", self.base_url);
        let found = self.http.get(&url, &query, None)?.success()?.json()?;
        let rows = found["observations"].as_array().into_iter().flatten();
        let rows: Vec<&Value> =
            rows.filter(|row| row.is_object() && !row["value"].is_null() && row["value"] != ".").collect();
        let Some(latest) = rows.first() else { return Ok(Vec::new()) };
        let history: Vec<_> =
            rows.iter().map(|row| format!("{}: {}", text(&row["date"]), text(&row["value"]))).collect();
        Ok(vec![SearchSource {
            url: format!("https://fred.stlouisfed.org/series/{id}"),
            title: Some(format!("FRED — {title}")),
            excerpt: format!(
                "Official FRED series {id}. Latest observation: {} = {}. Recent observations: {}.",
                text(&latest["date"]),
                text(&latest["value"]),
                history.join(", ")
            ),
            domain: Some("fred.stlouisfed.org".into()),
            published_at: latest["date"].as_str().and_then(py::parse_time),
            source_tier: SourceTier::OfficialPrimary,
            is_paywalled: false,
            metadata_json: json!({"series_id": id, "observations": rows}),
        }])
    }
}
