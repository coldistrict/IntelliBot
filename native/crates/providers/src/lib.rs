//! Everything IntelliBot asks other services: models, search, FRED, web pages and Polymarket.
//! Also the market, scoreboard and provider answers that depend on them.

mod billing;
mod http;
mod markets;
mod scoreboard;
mod status;
mod values;

use std::sync::Arc;

use ib_core::params::Params;
use ib_core::ports::{MarketSource, ModelClient, PageReader, RetrievalLane, SearchClient};
use ib_core::{Database, Result, Session, Settings};
use serde_json::Value;

use billing::Billing;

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
pub struct Api {
    settings: Arc<Settings>,
    database: Arc<Database>,
    billing: Billing,
}

impl Api {
    pub fn new(settings: Arc<Settings>, database: Arc<Database>) -> Self {
        Self { billing: Billing::new(settings.clone()), settings, database }
    }

    /// `None` when the method belongs to another part.
    pub fn call(&self, method: &str, params: &Value) -> Option<Result<Value>> {
        let p = &Params(params);
        let read = |work: fn(&mut Session, &Params) -> Result<Value>| {
            self.database.session().and_then(|mut s| work(&mut s, p))
        };
        Some(match method {
            "markets.list" => read(markets::list),
            "markets.get" => read(markets::get),
            "calibration.scoreboard" => read(|s, _| scoreboard::build(s)),
            "providers.status" => Ok(status::status(&self.settings)),
            "providers.check" => Ok(status::check(&self.settings)),
            "providers.billing" => p.flag("refresh").map(|refresh| self.billing.read(refresh == Some(true))),
            _ => return None,
        })
    }

    /// Check now and then every hour whether tracked markets have resolved.
    pub fn start_outcome_refresh(self: &Arc<Self>) {}
}
