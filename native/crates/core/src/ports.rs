//! What the pipeline needs from the outside world. Tests replace these with fixed answers.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::drafts::{Draft, SearchSource};
use crate::ledger::RunContext;
use crate::rows::{Market, RuleParse};
use crate::{Db, Error, Result};

/// One question for a model that must answer in a fixed JSON shape.
pub struct ModelCall<'a> {
    pub task_name: &'a str,
    pub prompt_version: &'a str,
    pub system_prompt: &'a str,
    pub user_prompt: &'a str,
    pub reasoning_effort: &'a str,
    /// xAI search tools. Empty for a plain question.
    pub tools: Vec<Value>,
    pub schema: Schema,
}

/// The JSON shape of an answer.
#[derive(Clone, Copy)]
pub struct Schema {
    pub name: &'static str,
    /// The schema as Python's Pydantic wrote it. The cache key contains it.
    pub json: &'static str,
    /// Check a reply and return it in the form the cache stores.
    pub validate: fn(Value) -> std::result::Result<Value, String>,
}

pub trait ModelClient: Send + Sync {
    fn provider(&self) -> &str;
    fn model(&self) -> &str;
    fn is_configured(&self) -> bool;

    /// Answer from the cache, or ask the provider. Every attempt goes into the ledger.
    fn generate(&self, db: &Db, ctx: &RunContext, call: &ModelCall) -> Result<Value>;

    /// Ask one question several times at once. Failed samples are left out.
    fn samples(&self, _: &Db, _: &RunContext, _: &ModelCall, _count: usize) -> Result<Vec<Value>> {
        Err(Error::runtime("This model does not support samples."))
    }
}

impl<'a> ModelCall<'a> {
    pub fn new<T: Draft>(
        task_name: &'a str,
        prompt_version: &'a str,
        system_prompt: &'a str,
        user_prompt: &'a str,
    ) -> Self {
        Self {
            task_name,
            prompt_version,
            system_prompt,
            user_prompt,
            reasoning_effort: "low",
            tools: Vec::new(),
            schema: T::schema(),
        }
    }

    pub fn ask<T: Draft>(&self, client: &dyn ModelClient, db: &Db, ctx: &RunContext) -> Result<T> {
        T::read(client.generate(db, ctx, self)?).map_err(|text| Error::provider("ValidationError", text))
    }
}

pub trait SearchClient: Send + Sync {
    /// No key means no results. A provider failure is an error. The topic `news` without domains
    /// means reports of the last month.
    fn search(
        &self,
        query: &str,
        max_results: usize,
        domains: &[String],
        topic: &str,
    ) -> Result<Vec<SearchSource>>;
}

/// A dedicated source for one kind of question, such as FRED for economic data.
pub trait RetrievalLane: Send + Sync {
    fn name(&self) -> &str;
    fn retrieve(&self, rule_parse: &RuleParse) -> Result<Vec<SearchSource>>;
}

/// What a web page says. A page that cannot be read may still have a date in its address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebPage {
    /// The main text without menus and other clutter.
    pub text: Option<String>,
    /// The day it was published, by its own account.
    pub published_at: Option<DateTime<Utc>>,
}

/// Downloads web pages. Without a network there are none.
pub trait PageReader: Send + Sync {
    fn read(&self, url: &str) -> Option<WebPage>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarketRecord {
    pub polymarket_id: String,
    pub title: String,
    pub url: Option<String>,
    pub rules_text: Option<String>,
    pub description: Option<String>,
    pub yes_bid: Option<f64>,
    pub yes_ask: Option<f64>,
    pub no_bid: Option<f64>,
    pub no_ask: Option<f64>,
    pub liquidity: Option<f64>,
    pub volume_24h: Option<f64>,
    pub spread: Option<f64>,
    pub expiry_at: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub volume: Option<f64>,
    pub created_at: Option<DateTime<Utc>>,
    pub category: Option<String>,
    pub event_title: Option<String>,
    pub event_slug: Option<String>,
    pub image: Option<String>,
    pub featured: bool,
    pub is_new: bool,
    pub change_24h: Option<f64>,
    pub closed: bool,
    pub resolved_outcome: Option<String>,
    pub closed_time: Option<DateTime<Utc>>,
    pub yes_token_id: Option<String>,
    pub no_token_id: Option<String>,
}

impl From<&Market> for MarketRecord {
    fn from(market: &Market) -> Self {
        Self {
            polymarket_id: market.polymarket_id.clone(),
            title: market.title.clone(),
            url: market.url.clone(),
            rules_text: market.rules_text.clone(),
            description: market.description.clone(),
            yes_bid: market.yes_bid,
            yes_ask: market.yes_ask,
            no_bid: market.no_bid,
            no_ask: market.no_ask,
            liquidity: market.liquidity,
            volume_24h: market.volume_24h,
            spread: market.spread,
            expiry_at: market.expiry_at,
            status: market.status.clone(),
            yes_token_id: market.yes_token_id.clone(),
            no_token_id: market.no_token_id.clone(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PricePoint {
    pub observed_at: DateTime<Utc>,
    pub price: f64,
}

/// The public Polymarket feed. Read only: IntelliBot never trades.
pub trait MarketSource: Send + Sync {
    fn by_id(&self, id: &str) -> Result<Option<MarketRecord>>;
    fn by_url(&self, url: &str) -> Result<Option<MarketRecord>>;
    fn search(&self, claim: &str, limit: usize) -> Result<Vec<MarketRecord>>;
    /// `interval` is `1d`, `1w`, `1m` or `max`.
    fn price_history(&self, token_id: &str, interval: &str) -> Result<Vec<PricePoint>>;
}

pub type ById<'a, T> = HashMap<i32, &'a T>;
