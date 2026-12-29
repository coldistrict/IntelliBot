//! Finds the Polymarket market of a question and saves its current prices.

use chrono::{DateTime, Utc};
use ib_core::enums::{ExecutionResultMode, InputType};
use ib_core::ledger::{self, Event};
use ib_core::ports::{MarketRecord, PricePoint};
use ib_core::rows::{AnalysisRequest, Market};
use ib_core::{Error, Result, Session, matching, progress, py};
use serde_json::{Value, json};

use crate::Run;

const SEARCH_LIMIT: usize = 10;
const MAX_NEW_PRICES: usize = 500;

/// The price samples of both outcomes, as the feed gave them.
pub struct Prices {
    yes: Vec<PricePoint>,
    no: Vec<PricePoint>,
    unavailable: bool,
}

/// Whether a JSON value counts as set, by Python's rules.
pub fn is_set(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// The market's own probability for YES: the middle of its bid and ask.
pub fn prior(market: Option<&Market>) -> Option<f64> {
    let market = market?;
    Some(py::round((market.yes_bid? + market.yes_ask?) / 2.0, 4))
}

/// The market of a question and when it opened on Polymarket, if the feed says so.
type Linked = (Option<Market>, Option<DateTime<Utc>>);

impl Run<'_> {
    pub fn resolve_market(&self, request: &mut AnalysisRequest) -> Result<Linked> {
        let remote = self.processor.enable_remote_calls;
        if is_set(&request.input_payload["skip_market_lookup"]) {
            request.market_id = None;
            progress::skipped(request, "market_lookup", "Market linking was turned off.");
            self.save_with_market(request)?;
            return Ok((None, None));
        }
        let linked = match request.market_id {
            Some(id) => self.db.with(|s| Market::find(s, id))?,
            None => None,
        };
        if linked.is_some() && !remote {
            progress::skipped(request, "market_lookup", "Using the saved market in offline mode.");
            self.save(request)?;
            return Ok((linked, None));
        }
        progress::running(
            request,
            "market_lookup",
            if request.input_type == InputType::CustomClaim {
                "Searching Polymarket for a matching market prior."
            } else {
                "Resolving Polymarket market metadata and live pricing context."
            },
        );
        self.save(request)?;

        // A saved copy identifies the market. Its prices are never used for a new run.
        let confirmed = &request.input_payload["confirmed_polymarket_market_id"];
        let confirmed = is_set(confirmed)
            .then(|| confirmed.as_str().map_or_else(|| confirmed.to_string(), str::to_string));
        let known_id = linked.map(|market| market.polymarket_id).or(confirmed);
        let markets = &self.processor.markets;
        let input = &request.input_text;
        let must_exist = known_id.is_some() || request.input_type != InputType::CustomClaim;
        let record = match (known_id, request.input_type) {
            (Some(id), _) => markets.by_id(&id)?,
            (None, InputType::CustomClaim) => self.match_claim(input)?,
            (None, InputType::MarketId) => markets.by_id(input)?,
            (None, InputType::MarketUrl) => markets.by_url(input)?,
        };
        let Some(record) = record else {
            if remote && must_exist {
                return Err(Error::MarketSelection(
                    "Could not load an open Yes/No market. Check the market ID or URL and retry.".into(),
                ));
            }
            progress::complete(
                request,
                "market_lookup",
                "No confident match. Continuing without a market price.",
            );
            self.save(request)?;
            return Ok((None, None));
        };
        let has_ended = record.expiry_at.is_some_and(|expiry| expiry <= py::now());
        if remote && (record.status.as_deref() != Some("active") || has_ended) {
            return Err(Error::MarketSelection(
                "This market has ended or is no longer active. Choose an open market.".into(),
            ));
        }

        let opened = record.created_at;
        let prices = if remote { Some(self.read_prices(&record)?) } else { None };
        let market = self.db.with(|s| {
            let market = save_record(s, record)?;
            if let Some(prices) = &prices {
                self.save_prices(s, &market, prices)?;
            }
            Ok(market)
        })?;
        request.market_id = Some(market.id);
        progress::complete(request, "market_lookup", &format!("Loaded market context for {}.", market.title));
        self.save_with_market(request)?;
        Ok((Some(market), opened))
    }

    fn save_with_market(&self, request: &AnalysisRequest) -> Result<()> {
        self.db.with(|s| request.update(s, &["market_id"]))?;
        self.save(request)
    }

    /// Link a claim only to a market that clearly asks the same thing.
    fn match_claim(&self, claim: &str) -> Result<Option<MarketRecord>> {
        let mut records = Vec::new();
        if !self.processor.enable_remote_calls {
            let saved = self.db.with(|s| Market::select(s, "ORDER BY id LIMIT 200", &[]))?;
            records.extend(saved.iter().map(MarketRecord::from));
        }
        records.extend(self.processor.markets.search(claim, SEARCH_LIMIT)?);
        let best = matching::rank(claim, records).into_iter().next();
        Ok(best.filter(|(assessment, _)| assessment.auto_link).map(|(_, record)| record))
    }

    pub fn read_prices(&self, record: &MarketRecord) -> Result<Prices> {
        let mut unavailable = false;
        let mut read = |token: &Option<String>| {
            let Some(token) = token.as_ref().filter(|token| !token.is_empty()) else {
                return Ok(Vec::new());
            };
            match self.processor.markets.price_history(token, "1m") {
                Err(Error::MarketFeed(_)) => {
                    unavailable = true;
                    Ok(Vec::new())
                }
                points => points,
            }
        };
        Ok(Prices { yes: read(&record.yes_token_id)?, no: read(&record.no_token_id)?, unavailable })
    }

    /// Add the samples that are not saved yet.
    pub fn save_prices(&self, s: &mut Session, market: &Market, prices: &Prices) -> Result<()> {
        let mut added = 0;
        for (outcome, token, points) in
            [("yes", &market.yes_token_id, &prices.yes), ("no", &market.no_token_id, &prices.no)]
        {
            let points = &points[points.len().saturating_sub(MAX_NEW_PRICES)..];
            let values: Vec<_> = points.iter().map(|point| point.price).collect();
            let times: Vec<_> = points.iter().map(|point| point.observed_at).collect();
            added += s.execute(
                "INSERT INTO market_price_points \
                 (market_id, token_id, outcome, price, observed_at, fetched_at) \
                 SELECT $1, $2, $3, price, observed_at, $4 \
                 FROM unnest($5::float8[], $6::timestamptz[]) AS sample (price, observed_at) \
                 ON CONFLICT (market_id, token_id, observed_at) DO NOTHING",
                &[&market.id, token, &outcome, &py::now(), &values, &times],
            )?;
        }
        let mode = if added > 0 { ExecutionResultMode::Model } else { ExecutionResultMode::Skipped };
        let detail = json!({
            "market_id": market.polymarket_id,
            "points_added": added,
            "unavailable": prices.unavailable,
        });
        let event = Event::new("market_lookup", "price_history", mode);
        ledger::record(s, &self.ctx, Event { provider: Some("polymarket_data"), detail, ..event })
    }
}

/// Create the market or bring the saved one up to date.
fn save_record(s: &mut Session, record: MarketRecord) -> Result<Market> {
    let known = Market::select(s, "WHERE polymarket_id = $1", &[&record.polymarket_id])?.pop();
    let now = py::now();
    let mut market = Market {
        id: known.as_ref().map_or(0, |market| market.id),
        polymarket_id: record.polymarket_id,
        title: record.title,
        url: record.url,
        rules_text: record.rules_text,
        description: record.description,
        yes_bid: record.yes_bid,
        yes_ask: record.yes_ask,
        no_bid: record.no_bid,
        no_ask: record.no_ask,
        liquidity: record.liquidity,
        volume_24h: record.volume_24h,
        spread: record.spread,
        expiry_at: record.expiry_at,
        status: record.status,
        yes_token_id: record.yes_token_id,
        no_token_id: record.no_token_id,
        resolved_outcome: known.as_ref().and_then(|market| market.resolved_outcome.clone()),
        resolved_at: known.as_ref().and_then(|market| market.resolved_at),
        created_at: known.as_ref().map_or(now, |market| market.created_at),
        updated_at: now,
    };
    if known.is_none() {
        market.insert(s)?;
    } else {
        market.update(
            s,
            &[
                "title",
                "url",
                "rules_text",
                "description",
                "yes_bid",
                "yes_ask",
                "no_bid",
                "no_ask",
                "liquidity",
                "volume_24h",
                "spread",
                "expiry_at",
                "status",
                "yes_token_id",
                "no_token_id",
            ],
        )?;
    }
    Ok(market)
}
