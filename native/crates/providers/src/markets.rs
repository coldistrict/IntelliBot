//! Answers to `markets.*`.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use ib_core::params::Params;
use ib_core::ports::{MarketRecord, MarketSource};
use ib_core::rows::Market;
use ib_core::values::ToJson;
use ib_core::{Database, Error, Result, Session, fields, matching, py};
use regex::Regex;
use serde_json::{Value, json};

use crate::polymarket::{INTERVALS, Page, Polymarket, TOPICS, VIEWS, WORTH_RESEARCHING};
use crate::signals;

/// A failed read of the live feed is not the same as an empty answer.
fn feed_error(error: Error) -> Error {
    if let Error::MarketFeed(text) = error { Error::api(502, text) } else { error }
}

/// The value of `name`, or `default` without one. Any other value is refused.
fn choice(p: &Params, name: &str, default: &str, choices: &[&str]) -> Result<String> {
    if p.0.get(name).is_none_or(Value::is_null) { Ok(default.into()) } else { p.one_of(name, choices) }
}

pub fn discover(database: &Arc<Database>, feed: &Polymarket, p: &Params) -> Result<Value> {
    static CURSOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("^[0-9]{1,3}[.][A-Za-z0-9_=-]*$").expect("a valid pattern"));
    let query = p.text("q", 200)?;
    let view = choice(p, "view", "popular", VIEWS)?;
    let limit = p.int("limit", 70, 1, 70)? as usize;
    let cursor = p.text("cursor", 2000)?;
    if cursor.as_ref().is_some_and(|cursor| !CURSOR.is_match(cursor)) {
        return Err(p.invalid("cursor"));
    }
    let is_search = query.as_deref().is_some_and(|query| !query.trim().is_empty());
    let page = if view == WORTH_RESEARCHING && !is_search {
        let found = feed.worth_researching(&topics(p)?).map_err(feed_error)?;
        let known = researched_events(&mut database.session()?)?;
        Page { items: one_per_new_event(found, known, limit), next_cursor: None }
    } else {
        feed.discover(query.as_deref(), &view, limit, cursor.as_deref()).map_err(feed_error)?
    };
    let signals = signals::for_records(&mut database.session()?, &page.items)?;
    let items: Vec<_> =
        page.items.iter().zip(signals).map(|(record, signal)| public(record, signal)).collect();
    Ok(json!({
        "total": items.len(),
        "items": items,
        "has_more": page.next_cursor.is_some(),
        "next_cursor": page.next_cursor,
    }))
}

/// The chosen topics, sent as `economy,tech`.
fn topics(p: &Params) -> Result<Vec<&'static str>> {
    let chosen = p.text("topics", 200)?.ok_or_else(|| p.invalid("topics"))?;
    let known = |name: &str| TOPICS.iter().map(|(key, _, _)| *key).find(|key| *key == name);
    let names = chosen.split(',').filter(|name| !name.is_empty());
    names.map(|name| known(name).ok_or_else(|| p.invalid("topics"))).collect()
}

/// The event in `https://polymarket.com/event/<event>/<market>`.
fn event(url: &str) -> Option<&str> {
    url.split('/').nth(4)
}

/// The events with a market that was analyzed, or is being analyzed now.
fn researched_events(s: &mut Session) -> Result<HashSet<String>> {
    let rows = s.query(
        "SELECT DISTINCT m.url FROM markets m JOIN analysis_requests q ON q.market_id = m.id
         WHERE m.url IS NOT NULL AND q.status <> 'failed'",
        &[],
    )?;
    Ok(rows.iter().filter_map(|row| event(row.get(0)).map(str::to_string)).collect())
}

/// The most traded market of each other event, the first to end on top. The markets of one
/// event ask nearly the same question.
fn one_per_new_event(found: Vec<MarketRecord>, mut seen: HashSet<String>, limit: usize) -> Vec<MarketRecord> {
    let is_new = |record: &MarketRecord| {
        record.url.as_deref().and_then(event).is_some_and(|event| seen.insert(event.to_string()))
    };
    let mut items: Vec<_> = found.into_iter().filter(is_new).collect();
    items.sort_by_key(|record| record.expiry_at);
    items.truncate(limit);
    items
}

pub fn remote(database: &Arc<Database>, feed: &dyn MarketSource, p: &Params) -> Result<Value> {
    let id = p.text("polymarket_id", 1000)?.ok_or_else(|| p.invalid("polymarket_id"))?;
    let live = feed.by_id(&id)?;
    let s = &mut database.session()?;
    let (record, cached_at) = match live {
        Some(record) => (record, None),
        None => {
            let saved = Market::select(s, "WHERE polymarket_id = $1", &[&id])?.pop();
            let saved =
                saved.ok_or_else(|| Error::api(404, "No Yes/No market was available for this ID."))?;
            // The saved copy stays readable, but its prices are not today's.
            let record = MarketRecord { status: Some("cached".into()), ..MarketRecord::from(&saved) };
            (record, Some(saved.updated_at))
        }
    };
    let signal = signals::for_records(s, std::slice::from_ref(&record))?.remove(0);
    let mut answer = public(&record, signal);
    answer["cached_at"] = cached_at.to_json();
    Ok(answer)
}

fn public(record: &MarketRecord, signal: Value) -> Value {
    json!({
        "polymarket_id": record.polymarket_id,
        "title": record.title,
        "url": record.url,
        "rules_text": record.rules_text,
        "description": record.description,
        "yes_bid": record.yes_bid,
        "yes_ask": record.yes_ask,
        "no_bid": record.no_bid,
        "no_ask": record.no_ask,
        "liquidity": record.liquidity,
        "volume_24h": record.volume_24h,
        "spread": record.spread,
        "expiry_at": record.expiry_at.to_json(),
        "status": record.status,
        "category": record.category,
        "event_title": record.event_title,
        "event_slug": record.event_slug,
        "image": record.image,
        "featured": record.featured,
        "is_new": record.is_new,
        "yes_token_id": record.yes_token_id,
        "change_24h": record.change_24h,
        "cached_at": null,
        "research_edge_signal": signal,
    })
}

pub fn history(feed: &dyn MarketSource, p: &Params) -> Result<Value> {
    let token = p.text("token_id", 80)?;
    let token = token.filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()));
    let token = token.ok_or_else(|| p.invalid("token_id"))?;
    let interval = choice(p, "interval", "1w", INTERVALS)?;
    let points = feed.price_history(&token, &interval).map_err(feed_error)?;
    Ok(points
        .iter()
        .map(|point| json!({"observed_at": point.observed_at.to_json(), "price": point.price}))
        .collect())
}

/// Ranks the live markets an analysis would choose from. A saved price cannot prove a match.
pub fn link_candidates(feed: &dyn MarketSource, p: &Params) -> Result<Value> {
    let claim = p.text("custom_claim", 500)?.filter(|claim| py::len(claim) >= 5);
    let claim = claim.ok_or_else(|| p.invalid("custom_claim"))?;
    let mut ranked = matching::rank(&claim, feed.search(&claim, 10)?);
    ranked.truncate(5);
    let next_scores = ranked.iter().skip(1).map(|(next, _)| next.score).chain([0.0]);
    let candidates: Vec<_> = ranked
        .iter()
        .zip(next_scores)
        .map(|((found, record), next_score)| {
            json!({
                "market_id": record.polymarket_id,
                "title": record.title,
                "score": found.score,
                "margin": py::round(found.score - next_score, 4),
                "reason_codes": found.reason_codes,
                "confidence": found.confidence,
            })
        })
        .collect();
    let auto_link = ranked.first().is_some_and(|(found, _)| found.auto_link);
    Ok(json!({"candidates": candidates, "auto_link": auto_link}))
}

pub fn list(s: &mut Session, p: &Params) -> Result<Value> {
    let limit = p.int("limit", 25, 1, 100)?;
    let offset = p.int("offset", 0, 0, i64::MAX)?;
    let total: i64 = s.query_one("SELECT count(*) FROM markets", &[])?.get(0);
    let markets =
        Market::select(s, "ORDER BY updated_at DESC, id DESC LIMIT $1 OFFSET $2", &[&limit, &offset])?;
    let items: Vec<_> = markets.iter().map(|market| market.json(fields::MARKET)).collect();
    Ok(json!({"items": items, "total": total}))
}

pub fn get(s: &mut Session, p: &Params) -> Result<Value> {
    let market = Market::find(s, p.id("id")?)?.ok_or_else(|| Error::api(404, "Market not found."))?;
    Ok(market.json(fields::MARKET).into())
}
