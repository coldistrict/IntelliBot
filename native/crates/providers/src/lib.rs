//! Everything IntelliBot asks other services: models, search, FRED, web pages and Polymarket.
//! Also the market, scoreboard and provider answers that depend on them.

use std::sync::Arc;

use ib_core::ports::{MarketSource, ModelClient, PageReader, RetrievalLane, SearchClient};
use ib_core::{Database, Result, Settings};
use serde_json::Value;

/// The services an analysis uses.
pub struct Providers {
    pub openai: Arc<dyn ModelClient>,
    pub xai: Arc<dyn ModelClient>,
    pub search: Arc<dyn SearchClient>,
    pub markets: Arc<dyn MarketSource>,
    pub lanes: Vec<Arc<dyn RetrievalLane>>,
    pub pages: Arc<dyn PageReader>,
}

impl Providers {
    /// With `enabled` off, every service answers as if it had no key and no network.
    pub fn new(_settings: &Arc<Settings>, _enabled: bool) -> Self {
        todo!("providers")
    }
}

/// Answers to `markets.*`, `calibration.*` and `providers.*`.
pub struct Api {}

impl Api {
    pub fn new(_settings: Arc<Settings>, _database: Arc<Database>) -> Self {
        Self {}
    }

    /// `None` when the method belongs to another part.
    pub fn call(&self, _method: &str, _params: &Value) -> Option<Result<Value>> {
        None
    }

    /// Check now and then every hour whether tracked markets have resolved.
    pub fn start_outcome_refresh(self: &Arc<Self>) {}
}
