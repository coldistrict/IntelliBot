//! Everything IntelliBot asks other services: models, search, FRED, web pages and Polymarket.
//! Also the market, scoreboard and provider answers that depend on them.

mod billing;
mod dates;
mod http;
mod markets;
mod models;
mod outcomes;
mod pages;
mod polymarket;
mod scoreboard;
mod search;
mod signals;
mod status;
#[cfg(test)]
mod tests;
mod values;

use std::sync::Arc;
use std::time::Duration;

use ib_core::params::Params;
use ib_core::ports::{MarketSource, ModelClient, PageReader, RetrievalLane, SearchClient};
use ib_core::{Database, Result, Session, Settings, log};
use serde_json::Value;

use billing::Billing;
use models::Model;
use outcomes::{Outcomes, Summary};
use pages::WebPages;
use polymarket::Polymarket;
use search::{Fred, Tavily};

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
    pub fn new(settings: &Arc<Settings>, enabled: bool) -> Self {
        Self {
            openai: Arc::new(Model::openai(settings, enabled)),
            xai: Arc::new(Model::xai(settings, enabled)),
            search: Arc::new(Tavily::new(settings, enabled)),
            markets: Arc::new(Polymarket::new(settings, enabled)),
            lanes: vec![Arc::new(Fred::new(settings, enabled))],
            pages: Arc::new(WebPages::new(enabled)),
        }
    }
}

/// Answers to `markets.*`, `calibration.*` and `providers.*`.
pub struct Api {
    settings: Arc<Settings>,
    database: Arc<Database>,
    billing: Billing,
    feed: Polymarket,
    outcomes: Outcomes,
}

impl Api {
    pub fn new(settings: Arc<Settings>, database: Arc<Database>) -> Self {
        Self {
            billing: Billing::new(settings.clone()),
            feed: Polymarket::new(&settings, true),
            outcomes: Outcomes::default(),
            settings,
            database,
        }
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
            "markets.discover" => markets::discover(&self.database, &self.feed, p),
            "markets.remote" => markets::remote(&self.database, &self.feed, p),
            "markets.history" => markets::history(&self.feed, p),
            "markets.link_candidates" => markets::link_candidates(&self.feed, p),
            "calibration.refresh" => self.refresh_outcomes(true).map(Summary::json),
            "calibration.scoreboard" => read(|s, _| scoreboard::build(s)),
            "providers.status" => Ok(status::status(&self.settings)),
            "providers.check" => Ok(status::check(&self.settings)),
            "providers.billing" => p.flag("refresh").map(|refresh| self.billing.read(refresh == Some(true))),
            _ => return None,
        })
    }

    fn refresh_outcomes(&self, force: bool) -> Result<Summary> {
        let cooldown = Duration::from_secs(self.settings.outcome_refresh_cooldown_seconds);
        self.outcomes.refresh(&self.database, &self.feed, cooldown, force)
    }

    /// Check now and then every hour whether tracked markets have resolved. A first check that
    /// fails, for example because the database is still starting, is repeated soon.
    pub fn start_outcome_refresh(self: &Arc<Self>) {
        let api = Arc::downgrade(self);
        let interval = Duration::from_secs(self.settings.outcome_refresh_interval_minutes.max(1) * 60);
        let retry = Duration::from_secs(self.settings.outcome_refresh_startup_retry_seconds.max(1));
        let work = move || {
            let mut started = false;
            // The thread ends with the app's last use of `Api`.
            while let Some(api) = api.upgrade() {
                match api.refresh_outcomes(false) {
                    Ok(_) => started = true,
                    Err(error) => log(format!("The scheduled outcome check failed ({}).", error.class())),
                }
                drop(api);
                std::thread::sleep(if started { interval } else { retry });
            }
        };
        if std::thread::Builder::new().name("outcome-checks".into()).spawn(work).is_err() {
            log("The outcome checks could not start.");
        }
    }
}
