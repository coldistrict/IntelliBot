//! Finds out how the markets behind published forecasts ended.

use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use ib_core::db::lock;
use ib_core::enums::SnapshotType;
use ib_core::ports::{MarketRecord, MarketSource};
use ib_core::rows::{Market, Snapshot};
use ib_core::{Database, Result, Session, log, py};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub markets_checked: usize,
    pub newly_resolved: usize,
    pub still_open: usize,
    pub lookup_failures: usize,
}

impl Summary {
    pub fn json(self) -> Value {
        json!({
            "markets_checked": self.markets_checked,
            "newly_resolved": self.newly_resolved,
            "still_open": self.still_open,
            "lookup_failures": self.lookup_failures,
        })
    }
}

/// Lets one check run at a time. Anyone who asks meanwhile gets the previous result.
#[derive(Default)]
pub struct Outcomes {
    finished_at: Mutex<Option<Instant>>,
    last: Mutex<Summary>,
}

impl Outcomes {
    /// Without `force`, a check that finished less than `cooldown` ago is not repeated.
    pub fn refresh(
        &self,
        database: &Arc<Database>,
        markets: &dyn MarketSource,
        cooldown: Duration,
        force: bool,
    ) -> Result<Summary> {
        let mut finished_at = match self.finished_at.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(broken)) => broken.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(*lock(&self.last)),
        };
        if !force && finished_at.is_some_and(|at| at.elapsed() < cooldown) {
            return Ok(*lock(&self.last));
        }
        // Requests from the same burst still find the lock held when the check itself is quick.
        std::thread::sleep(Duration::from_millis(50));
        let summary = check(database, markets)?;
        *lock(&self.last) = summary;
        *finished_at = Some(Instant::now());
        Ok(summary)
    }
}

fn check(database: &Arc<Database>, source: &dyn MarketSource) -> Result<Summary> {
    let mut s = database.session()?;
    let tracked = Market::select(
        &mut s,
        "WHERE resolved_outcome IS NULL AND EXISTS \
         (SELECT FROM analysis_runs r WHERE r.market_id = markets.id) ORDER BY id",
        &[],
    )?;
    // No transaction stays open during the web requests.
    drop(s);
    let mut summary = Summary { markets_checked: tracked.len(), ..Summary::default() };
    let mut resolved = Vec::new();
    for market in tracked {
        match source.by_id(&market.polymarket_id)? {
            None => summary.lookup_failures += 1,
            Some(record) if record.resolved_outcome.is_some() => resolved.push((market, record)),
            Some(_) => summary.still_open += 1,
        }
    }
    summary.newly_resolved = resolved.len();

    let now = py::now();
    let mut s = database.session()?;
    for (market, record) in resolved {
        resolve(&mut s, market, record, now)?;
    }
    s.commit()?;
    log(format!("Checked {} market(s): {} resolved.", summary.markets_checked, summary.newly_resolved));
    Ok(summary)
}

fn resolve(s: &mut Session, mut market: Market, record: MarketRecord, now: DateTime<Utc>) -> Result<()> {
    let yes = record.resolved_outcome.as_deref() == Some("yes");
    market.resolved_outcome = record.resolved_outcome.clone();
    market.resolved_at = Some(record.closed_time.unwrap_or(now));
    market.status = Some("closed".into());
    market.update(s, &["resolved_outcome", "resolved_at", "status"])?;
    if Snapshot::select(s, "WHERE market_id = $1 AND snapshot_type = 'resolved'", &[&market.id])?.is_empty() {
        Snapshot {
            id: 0,
            market_id: market.id,
            analysis_run_id: None,
            snapshot_type: SnapshotType::Resolved,
            yes_bid: record.yes_bid,
            yes_ask: record.yes_ask,
            no_bid: record.no_bid,
            no_ask: record.no_ask,
            midpoint_yes: Some(if yes { 1.0 } else { 0.0 }),
            outcome: record.resolved_outcome,
            created_at: now,
        }
        .insert(s)?;
    }
    Ok(())
}
