//! The public Polymarket feed: markets and prices. It needs no key and is only read.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Datelike, TimeDelta, Utc};
use ib_core::ports::{MarketRecord, MarketSource, PricePoint};
use ib_core::{Error, Result, Settings, matching, parallel, py};
use serde_json::Value;

use crate::http::{Http, path_part};
use crate::values::{first_of, text, truthy};

/// Markets ending sooner are mostly automatic crypto and sports contracts. They fill
/// hundreds of rows with few Yes/No questions.
const CLOSING_SOON_LEAD: TimeDelta = TimeDelta::hours(48);
/// Stop after the usual number of batches, but keep looking while the page is empty.
const USUAL_BATCHES: usize = 3;
const MAX_BATCHES: usize = 6;

pub const VIEWS: &[&str] = &["popular", "trending", "liquidity", "closing_soon", "newest", WORTH_RESEARCHING];
/// Open questions that research can help with and that soon have an answer to learn from.
pub const WORTH_RESEARCHING: &str = "worth_researching";
/// The topics of that view, with the numbers Polymarket gives them. A market in several
/// topics is shown under the first one.
pub const TOPICS: [(&str, &str, &[&str]); 7] = [
    ("economy", "Economy", &["100328", "120"]),
    ("tech", "Tech", &["1401", "439"]),
    ("world", "World", &["100265", "101970"]),
    ("politics", "Politics", &["2"]),
    ("culture", "Culture", &["596"]),
    ("sports", "Sports", &["1"]),
    ("crypto", "Crypto", &["21"]),
];
/// How often someone posts, which words they say, or where Polymarket's own odds will be.
const COUNTING_TAGS: [&str; 3] = ["tweets-markets", "mention-markets", "derivatives"];
const RESEARCH_DAYS: [i64; 2] = [3, 30];
const OPEN_QUESTION: std::ops::RangeInclusive<f64> = 0.1..=0.9;
const MAX_SPREAD: f64 = 0.05;
const MIN_LIQUIDITY: f64 = 5000.0;
pub const INTERVALS: &[&str] = &["1d", "1w", "1m", "max"];

pub struct Polymarket {
    http: Http,
    markets_url: String,
    prices_url: String,
    enabled: bool,
}

#[derive(Debug, Default)]
pub struct Page {
    pub items: Vec<MarketRecord>,
    pub next_cursor: Option<String>,
}

impl Polymarket {
    pub fn new(settings: &Settings, enabled: bool) -> Self {
        Self {
            http: Http::new(8.0),
            markets_url: settings.polymarket_gamma_base_url.trim_end_matches('/').to_string(),
            prices_url: settings.polymarket_data_base_url.trim_end_matches('/').to_string(),
            enabled,
        }
    }

    pub fn discover(
        &self,
        query: Option<&str>,
        view: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<Page> {
        if !self.enabled {
            return Ok(Page::default());
        }
        if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
            let found = self
                .public_search(query, limit)
                .filter(Value::is_object)
                .ok_or_else(|| Error::MarketFeed("Polymarket search is temporarily unavailable.".into()))?;
            let mut items = search_records(&found);
            matching::sort_by_words(query, &mut items);
            items.truncate(limit);
            return Ok(Page { items, next_cursor: None });
        }

        let order = match view {
            "trending" => "volume24hr",
            "liquidity" => "liquidityNum",
            "closing_soon" => "endDate",
            "newest" => "createdAt",
            _ => "volumeNum",
        };
        // Page markets directly. Paging events then trimming children loses markets.
        // A page can end inside a Gamma batch, so our cursor is the number of raw rows
        // already used in that batch, a dot, then the Gamma cursor that loads it.
        let batch_size = (limit * 2).clamp(25, 100);
        let closing_soon = view == "closing_soon";
        let ends_after = py::now() + if closing_soon { CLOSING_SOON_LEAD } else { TimeDelta::zero() };
        let (used, batch_cursor) = cursor.and_then(|cursor| cursor.split_once('.')).unwrap_or_default();
        let mut start: usize = used.parse().unwrap_or(0);
        let mut batch_cursor = batch_cursor.to_string();
        let mut records = Records::default();
        for batch in 0..MAX_BATCHES {
            if !records.items.is_empty() && batch >= USUAL_BATCHES {
                break;
            }
            let mut query = vec![
                ("closed", "false".to_string()),
                ("limit", batch_size.to_string()),
                ("order", order.to_string()),
                ("ascending", closing_soon.to_string()),
                ("end_date_min", py::isoformat(ends_after)),
            ];
            if !batch_cursor.is_empty() {
                query.push(("after_cursor", batch_cursor.clone()));
            }
            let found = self.fetch(&self.markets_url, "/markets/keyset", &query).unwrap_or_default();
            let Some(rows) = found["markets"].as_array() else {
                if records.items.is_empty() {
                    return Err(Error::MarketFeed("Polymarket is temporarily unavailable.".into()));
                }
                break;
            };
            let next_batch = string(&found["next_cursor"]);
            for (index, row) in rows.iter().enumerate().skip(start) {
                if !is_binary(row) {
                    continue;
                }
                records.add(record(row, None));
                if records.items.len() == limit {
                    let next_cursor = if index + 1 < rows.len() {
                        Some(format!("{}.{batch_cursor}", index + 1))
                    } else {
                        next_batch.map(|next| format!("0.{next}"))
                    };
                    return Ok(Page { items: records.items, next_cursor });
                }
            }
            let Some(next) = next_batch else { return Ok(Page { items: records.items, next_cursor: None }) };
            (start, batch_cursor) = (0, next);
        }
        Ok(Page { items: records.items, next_cursor: Some(format!("{start}.{batch_cursor}")) })
    }

    /// The most traded markets of these topics that are worth researching.
    pub fn worth_researching(&self, topics: &[&str]) -> Result<Vec<MarketRecord>> {
        if !self.enabled {
            return Ok(Vec::new());
        }
        let [from, to] = RESEARCH_DAYS.map(|days| py::now() + TimeDelta::days(days));
        let chosen = TOPICS.iter().filter(|(key, _, _)| topics.contains(key));
        let tags: Vec<_> =
            chosen.flat_map(|(_, title, tags)| tags.iter().map(move |tag| (*title, *tag))).collect();
        let found = parallel::map(&tags, |(title, tag)| {
            let query = [
                ("closed", "false".to_string()),
                ("limit", "100".to_string()),
                ("order", "volume24hr".to_string()),
                ("ascending", "false".to_string()),
                ("end_date_min", py::isoformat(from)),
                ("end_date_max", py::isoformat(to)),
                ("liquidity_num_min", MIN_LIQUIDITY.to_string()),
                ("tag_id", tag.to_string()),
                ("include_tag", "true".to_string()),
            ];
            let found = self.fetch(&self.markets_url, "/markets/keyset", &query).unwrap_or_default();
            let rows = found["markets"]
                .as_array()
                .ok_or_else(|| Error::MarketFeed("Polymarket is temporarily unavailable.".into()))?;
            let usable = rows.iter().filter(|row| is_binary(row) && !only_counts(row));
            let records =
                usable.map(|row| MarketRecord { category: Some(title.to_string()), ..record(row, None) });
            Ok(records.collect::<Vec<_>>())
        })?;
        let mut records = Records::default();
        for record in found.into_iter().flatten().filter(|record| is_open_question(record, from, to)) {
            records.add(record);
        }
        records.items.sort_by(|a, b| b.volume_24h.unwrap_or(0.0).total_cmp(&a.volume_24h.unwrap_or(0.0)));
        Ok(records.items)
    }

    fn public_search(&self, query: &str, limit: usize) -> Option<Value> {
        let query = [
            ("q", query.to_string()),
            ("limit_per_type", limit.to_string()),
            ("events_status", "active".to_string()),
        ];
        self.fetch(&self.markets_url, "/public-search", &query)
    }

    fn fetch_market(&self, path: &str) -> Option<MarketRecord> {
        let found = self.fetch(&self.markets_url, path, &[]).filter(is_binary)?;
        Some(record(&found, None))
    }

    /// Try twice, but accept rate limits and permanent errors.
    fn fetch(&self, base: &str, path: &str, query: &[(&str, String)]) -> Option<Value> {
        for attempt in 0..2 {
            match self.http.get(&format!("{base}{path}"), query, None) {
                Ok(reply) if !matches!(reply.status, 408 | 500 | 502 | 503 | 504) => {
                    return reply.success().ok()?.json().ok();
                }
                Err(error)
                    if matches!(
                        error.class(),
                        "UnsupportedProtocol" | "DecodingError" | "TooManyRedirects"
                    ) =>
                {
                    return None;
                }
                _ => {}
            }
            if attempt == 0 {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        None
    }
}

impl MarketSource for Polymarket {
    fn by_id(&self, id: &str) -> Result<Option<MarketRecord>> {
        if !self.enabled {
            return Ok(None);
        }
        Ok(self
            .fetch_market(&format!("/markets/{}", path_part(id)))
            .filter(|found| found.polymarket_id == id))
    }

    fn by_url(&self, url: &str) -> Result<Option<MarketRecord>> {
        let Some(slug) = slug(url).filter(|_| self.enabled) else { return Ok(None) };
        let slug = path_part(slug);
        if let Some(found) = self.fetch_market(&format!("/markets/slug/{slug}")) {
            return Ok(Some(found));
        }
        let event = self.fetch(&self.markets_url, &format!("/events/slug/{slug}"), &[]);
        let Some(event) = event.filter(Value::is_object) else { return Ok(None) };
        let mut choices = search_records(&serde_json::json!({"events": [event]}));
        if choices.len() > 1 {
            let text = "This event has several markets. Select one in Markets or use its ID.";
            return Err(Error::MarketSelection(text.into()));
        }
        Ok(choices.pop())
    }

    fn search(&self, claim: &str, limit: usize) -> Result<Vec<MarketRecord>> {
        if !self.enabled || claim.trim().is_empty() {
            return Ok(Vec::new());
        }
        // The feed may know a whole sentence only by its small words, so ask for the others too.
        let queries = [claim.to_string(), matching::keywords(claim)];
        let found = parallel::map(&queries, |query| Ok(self.public_search(query, limit)))?;
        let found = found.iter().flatten().flat_map(search_records).collect();
        // One event can have a hundred markets, so take the best and not the first.
        Ok(matching::rank(claim, found).into_iter().map(|(_, record)| record).take(limit).collect())
    }

    fn price_history(&self, token_id: &str, interval: &str) -> Result<Vec<PricePoint>> {
        if !self.enabled || token_id.is_empty() {
            return Ok(Vec::new());
        }
        // Each range fits within one page of 10,000 rows, including the last tick.
        let bucket_seconds = match interval {
            "1d" => 600,
            "1w" => 3_600,
            "1m" => 10_800,
            _ => 43_200,
        };
        let query = [
            ("token_id", token_id.to_string()),
            ("interval", interval.to_string()),
            ("bucket_seconds", bucket_seconds.to_string()),
        ];
        let found = self.fetch(&self.prices_url, "/prices-history", &query).unwrap_or_default();
        let rows = found["data"]
            .as_array()
            .ok_or_else(|| Error::MarketFeed("Price history is temporarily unavailable.".into()))?;
        // A repeated time keeps its last price.
        let mut points = BTreeMap::new();
        for row in rows {
            let time = number(&row["timestamp"]).and_then(from_seconds);
            let price = number(&row["price"]).filter(|price| (0.0..=1.0).contains(price));
            if let (Some(time), Some(price)) = (time, price) {
                points.insert(time, price);
            }
        }
        Ok(points.into_iter().map(|(observed_at, price)| PricePoint { observed_at, price }).collect())
    }
}

fn from_seconds(seconds: f64) -> Option<DateTime<Utc>> {
    let time = DateTime::from_timestamp_micros((seconds * 1e6).round_ties_even() as i64)?;
    (1..=9999).contains(&time.year()).then_some(time)
}

/// The last part of the address's path.
fn slug(url: &str) -> Option<&str> {
    let url = url.split(['?', '#']).next()?;
    let path =
        url.split_once("://").map_or(url, |(_, rest)| rest.split_once('/').map_or("", |(_, path)| path));
    path.split('/').rfind(|part| !part.is_empty())
}

/// Open markets, each one once.
#[derive(Default)]
struct Records {
    items: Vec<MarketRecord>,
    seen: HashSet<String>,
}

impl Records {
    fn add(&mut self, record: MarketRecord) {
        let open = record.status.as_deref() == Some("active")
            && record.expiry_at.is_none_or(|expiry| expiry > Utc::now());
        if open && !record.polymarket_id.is_empty() && self.seen.insert(record.polymarket_id.clone()) {
            self.items.push(record);
        }
    }
}

fn search_records(found: &Value) -> Vec<MarketRecord> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let mut records = Records::default();
    for market in list(&found["markets"]).iter().filter(|market| is_binary(market)) {
        records.add(record(market, None));
    }
    for event in list(&found["events"]) {
        for market in list(&event["markets"]).iter().filter(|market| is_binary(market)) {
            records.add(record(market, Some(&event)));
        }
    }
    records.items
}

fn only_counts(market: &Value) -> bool {
    let mut tags = market["tags"].as_array().into_iter().flatten();
    tags.any(|tag| tag["slug"].as_str().is_some_and(|slug| COUNTING_TAGS.contains(&slug)))
}

/// Not nearly settled, cheap enough to trade, and over in a few days or weeks.
fn is_open_question(record: &MarketRecord, from: DateTime<Utc>, to: DateTime<Utc>) -> bool {
    let middle = record.yes_bid.zip(record.yes_ask).map(|(bid, ask)| (bid + ask) / 2.0);
    middle.is_some_and(|price| OPEN_QUESTION.contains(&price))
        && record.spread.is_some_and(|spread| spread <= MAX_SPREAD)
        && record.liquidity.is_some_and(|liquidity| liquidity >= MIN_LIQUIDITY)
        && record.expiry_at.is_some_and(|expiry| (from..=to).contains(&expiry))
}

fn is_binary(market: &Value) -> bool {
    let mut labels: Vec<_> = labels(&market["outcomes"]);
    labels.sort();
    labels == ["no", "yes"]
}

fn labels(outcomes: &Value) -> Vec<String> {
    strings(outcomes).iter().map(|label| label.trim().to_lowercase()).collect()
}

/// `event` is the search result that lists this market. Other answers name it inside the market.
fn record(market: &Value, event: Option<&Value>) -> MarketRecord {
    let outcomes = labels(&market["outcomes"]);
    let token_field = if market["version"] == "v2" { "positionIds" } else { "clobTokenIds" };
    let tokens = strings(&market[token_field]);
    let prices = strings(&market["outcomePrices"]);
    let side = |name: &str| outcomes.iter().position(|label| label == name);
    let price = |name: &str| number(&Value::from(prices.get(side(name)?)?.as_str()));
    let token = |name: &str| tokens.get(side(name)?).cloned();

    let quote = |name: &str| number(&market[name]).filter(|price| 0.0 < *price && *price < 1.0);
    let (mut bid, mut ask) = (quote("bestBid"), quote("bestAsk"));
    if let (Some(high), Some(low)) = (bid, ask)
        && high > low
    {
        (bid, ask) = (None, None);
    }
    let complement = |price: Option<f64>| price.map(|price| py::round(1.0 - price, 8));
    // Quotes and price changes describe the first outcome.
    let mut change = number(&market["oneDayPriceChange"]);
    if outcomes.first().is_some_and(|label| label == "no") {
        (bid, ask) = (complement(ask), complement(bid));
        change = change.map(|change| -change);
    }

    let own_event = &market["events"][0];
    let listed = event.unwrap_or(&Value::Null);
    let from_event = |name: &str| string(&listed[name]).or_else(|| string(&own_event[name]));
    let event_slug = from_event("slug");
    let event_image = string(first_of(listed, &["image", "icon"])).or_else(|| string(&own_event["image"]));
    let slug = string(&market["slug"]);
    let path = match (&event_slug, &slug) {
        (Some(event), Some(slug)) if event != slug => Some(format!("{event}/{slug}")),
        (event, slug) => event.clone().or_else(|| slug.clone()),
    };
    let closed = flag(&market["closed"]);
    let status = if closed { Some("closed") } else { flag(&market["active"]).then_some("active") };
    let question = first_of(market, &["question"]);
    MarketRecord {
        polymarket_id: Some(&market["id"]).filter(|id| truthy(id)).map(text).unwrap_or_default(),
        title: if question.is_null() { "Untitled Polymarket market".into() } else { text(question) },
        url: path.map(|path| format!("https://polymarket.com/event/{path}")),
        rules_text: market["resolutionSource"].as_str().map(str::to_string),
        description: market["description"].as_str().map(str::to_string),
        yes_bid: bid,
        yes_ask: ask,
        no_bid: complement(ask),
        no_ask: complement(bid),
        change_24h: change,
        liquidity: number(first_of(market, &["liquidityNum", "liquidity"])),
        volume_24h: number(first_of(market, &["volume24hr", "volume24hrClob", "volume_24hr"])),
        spread: bid.zip(ask).map(|(bid, ask)| py::round((ask - bid).max(0.0), 6)),
        expiry_at: time(first_of(market, &["endDate", "endDateIso"])),
        status: status.map(str::to_string),
        volume: number(first_of(market, &["volumeNum", "volume"])),
        created_at: time(first_of(market, &["createdAt", "creationDate"])),
        category: from_event("category").or_else(|| string(&market["category"])),
        event_title: from_event("title"),
        event_slug,
        image: string(first_of(market, &["image", "icon"])).or(event_image),
        featured: truthy(&listed["featured"]) || flag(&own_event["featured"]) || flag(&market["featured"]),
        is_new: truthy(&listed["new"]) || flag(&market["new"]),
        closed,
        resolved_outcome: resolved_outcome(market, closed, price("yes"), price("no")),
        closed_time: time(first_of(market, &["closedTime", "umaEndDate"])),
        yes_token_id: token("yes"),
        no_token_id: token("no"),
    }
}

/// Only prices of exactly 1 and 0 settle a closed market.
fn resolved_outcome(market: &Value, closed: bool, yes: Option<f64>, no: Option<f64>) -> Option<String> {
    let settled = string(&market["umaResolutionStatus"]).is_none_or(|text| text.to_lowercase() == "resolved");
    match (yes?, no?) {
        (1.0, 0.0) if closed && settled => Some("yes".into()),
        (0.0, 1.0) if closed && settled => Some("no".into()),
        _ => None,
    }
}

/// A list, or the text of one: the feed sends `"[\"Yes\", \"No\"]"`.
fn strings(value: &Value) -> Vec<String> {
    let all = |items: &[Value]| items.iter().map(text).collect();
    match value {
        Value::Array(items) => all(items),
        Value::String(list) => match serde_json::from_str(list) {
            Ok(Value::Array(items)) => all(&items),
            Ok(_) => Vec::new(),
            Err(_) => {
                list.split(',').map(str::trim).filter(|part| !part.is_empty()).map(str::to_string).collect()
            }
        },
        _ => Vec::new(),
    }
}

fn string(value: &Value) -> Option<String> {
    if value.is_null() {
        return None;
    }
    Some(text(value).trim().to_string()).filter(|text| !text.is_empty())
}

fn number(value: &Value) -> Option<f64> {
    let number = value.as_f64().or_else(|| value.as_str()?.trim().parse().ok());
    number.filter(|number| number.is_finite())
}

fn flag(value: &Value) -> bool {
    match value {
        Value::String(text) => matches!(text.trim().to_lowercase().as_str(), "1" | "true" | "yes"),
        Value::Bool(_) | Value::Number(_) => truthy(value),
        _ => false,
    }
}

fn time(value: &Value) -> Option<DateTime<Utc>> {
    let text = value.as_str()?;
    // `closedTime` ends in a bare hour: "2026-06-01 12:30:00+00".
    let short = text.len() > 13 && matches!(text.as_bytes()[text.len() - 3], b'+' | b'-');
    if short { py::parse_time(&format!("{text}:00")) } else { py::parse_time(text) }
}
