//! Whether the latest analysis of a market still shows an edge over the live price.

use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};
use ib_core::enums::*;
use ib_core::ports::MarketRecord;
use ib_core::values::ToJson;
use ib_core::{Result, Session, py};
use serde_json::{Value, json};

const FRICTION_BUFFER: f64 = 0.02;
const MAX_AGE: TimeDelta = TimeDelta::hours(24);

/// The latest finished analysis of a market.
struct Run {
    request_id: i32,
    recommendation: RecommendationLabel,
    has_recommendation: bool,
    confidence: ConfidenceLabel,
    priced_in_risk: Option<PricedInRiskLabel>,
    quality: RunQuality,
    p_hat: Option<f64>,
    p_low: Option<f64>,
    p_high: Option<f64>,
    created_at: DateTime<Utc>,
}

/// One signal per record, in the same order.
pub fn for_records(s: &mut Session, records: &[MarketRecord]) -> Result<Vec<Value>> {
    let ids: Vec<&str> = records.iter().map(|record| record.polymarket_id.as_str()).collect();
    let rows = s.query(
        "SELECT DISTINCT ON (m.id) m.polymarket_id, r.request_id, r.recommendation_label,
                r.confidence_label, r.priced_in_risk_label, r.quality_state, r.p_hat, r.p_low, r.p_high,
                r.created_at, EXISTS (SELECT FROM recommendations c WHERE c.analysis_run_id = r.id) AS checked
         FROM markets m JOIN analysis_runs r ON r.market_id = m.id
         JOIN analysis_requests q ON q.id = r.request_id
         WHERE m.polymarket_id = ANY($1) AND q.status = 'complete'
         ORDER BY m.id, r.created_at DESC, r.id DESC",
        &[&ids],
    )?;
    let mut runs = HashMap::new();
    for row in &rows {
        let run = Run {
            request_id: row.try_get("request_id")?,
            recommendation: row.try_get("recommendation_label")?,
            has_recommendation: row.try_get("checked")?,
            confidence: row.try_get("confidence_label")?,
            priced_in_risk: row.try_get("priced_in_risk_label")?,
            quality: row.try_get("quality_state")?,
            p_hat: row.try_get("p_hat")?,
            p_low: row.try_get("p_low")?,
            p_high: row.try_get("p_high")?,
            created_at: row.try_get("created_at")?,
        };
        runs.insert(row.try_get::<_, String>("polymarket_id")?, run);
    }
    Ok(records.iter().map(|record| signal(runs.get(&record.polymarket_id), record)).collect())
}

fn signal(run: Option<&Run>, record: &MarketRecord) -> Value {
    let Some(run) = run else {
        return json!({
            "status": "analysis_needed",
            "side": null,
            "win_probability": null,
            "conservative_probability": null,
            "live_price": null,
            "edge_after_buffer": null,
            "confidence": null,
            "analysis_id": null,
            "analyzed_at": null,
            "reason": "Run the research analysis to check whether the market price offers verified edge.",
        });
    };
    let (side, win, conservative, price) = match run.recommendation {
        RecommendationLabel::LeanYes => (Some("yes"), run.p_hat, run.p_low, record.yes_ask),
        RecommendationLabel::LeanNo => {
            (Some("no"), run.p_hat.map(|p| 1.0 - p), run.p_high.map(|p| 1.0 - p), record.no_ask)
        }
        _ => (None, None, None, None),
    };
    let price = price.filter(|price| 0.0 < *price && *price < 1.0);
    let edge = conservative.zip(price).map(|(p, price)| py::round(p - price - FRICTION_BUFFER, 4));
    let problem = problem(run, record, side.is_some(), conservative, edge);
    json!({
        "status": if problem.is_none() { "favorable" } else { "no_favorable_setup" },
        "side": side,
        "win_probability": win,
        "conservative_probability": conservative,
        "live_price": price,
        "edge_after_buffer": edge,
        "confidence": run.confidence,
        "analysis_id": run.request_id,
        "analyzed_at": run.created_at.to_json(),
        "reason": problem.map_or_else(
            || format!(
                "{} has verified conservative edge over the live price after a 2% execution buffer.",
                side.unwrap_or_default().to_uppercase()
            ),
            str::to_string,
        ),
    })
}

/// The first check that fails. A setup is favorable exactly when there is none, so the
/// reason on screen always fits the decision.
fn problem(
    run: &Run,
    record: &MarketRecord,
    has_side: bool,
    conservative: Option<f64>,
    edge: Option<f64>,
) -> Option<&'static str> {
    let now = py::now();
    let age = now - run.created_at;
    let expired = record.expiry_at.is_some_and(|expiry| expiry <= now);
    let checks = [
        (run.quality == RunQuality::Invalid, "The latest run has insufficient usable evidence."),
        (!run.has_recommendation, "The latest analysis did not finish an executable edge check."),
        (!has_side, "The latest analysis does not recommend an executable side."),
        (
            expired || record.status.as_deref() != Some("active"),
            "This market is not active, so there is no actionable setup.",
        ),
        (
            age < TimeDelta::zero() || age > MAX_AGE,
            "The latest research is more than 24 hours old. Refresh it before acting.",
        ),
        (
            run.confidence == ConfidenceLabel::Low,
            "The latest research confidence is too low to verify price edge.",
        ),
        (
            run.priced_in_risk == Some(PricedInRiskLabel::High),
            "The latest analysis flags high priced-in risk.",
        ),
        (conservative.is_none_or(|p| p <= 0.5), "No side has a conservative win chance above 50%."),
        (
            edge.is_none_or(|edge| edge <= 0.0),
            "The current price no longer leaves positive edge after the 2% buffer.",
        ),
    ];
    checks.into_iter().find(|(failed, _)| *failed).map(|(_, reason)| reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Run {
        Run {
            request_id: 1,
            recommendation: RecommendationLabel::LeanYes,
            has_recommendation: true,
            confidence: ConfidenceLabel::High,
            priced_in_risk: Some(PricedInRiskLabel::Medium),
            quality: RunQuality::Clean,
            p_hat: Some(0.68),
            p_low: Some(0.62),
            p_high: Some(0.74),
            created_at: py::now(),
        }
    }

    fn market() -> MarketRecord {
        MarketRecord {
            polymarket_id: "mkt-1".into(),
            yes_ask: Some(0.55),
            no_ask: Some(0.45),
            status: Some("active".into()),
            ..MarketRecord::default()
        }
    }

    #[test]
    fn a_favorable_setup_shows_its_side_price_and_edge() {
        let yes = signal(Some(&run()), &market());
        assert_eq!(yes["status"], "favorable");
        assert_eq!(yes["side"], "yes");
        assert_eq!(yes["conservative_probability"], 0.62);
        assert_eq!(yes["live_price"], 0.55);
        assert_eq!(yes["edge_after_buffer"], 0.05);
        assert_eq!(
            yes["reason"],
            "YES has verified conservative edge over the live price after a 2% execution buffer."
        );

        let lean_no = Run {
            recommendation: RecommendationLabel::LeanNo,
            p_hat: Some(0.3),
            p_low: Some(0.24),
            p_high: Some(0.36),
            ..run()
        };
        let no = signal(Some(&lean_no), &MarketRecord { no_ask: Some(0.55), ..market() });
        assert_eq!((&no["status"], &no["side"]), (&json!("favorable"), &json!("no")));
        assert_eq!(no["conservative_probability"], 0.64);
        assert_eq!(no["edge_after_buffer"], 0.07);
    }

    #[test]
    fn each_failed_check_gives_its_own_reason() {
        let closed = MarketRecord { status: Some("closed".into()), ..market() };
        let expired = MarketRecord { expiry_at: Some(py::now()), ..market() };
        let old = py::now() - TimeDelta::hours(25);
        for (run, market, reason) in [
            (Run { has_recommendation: false, ..run() }, market(), "did not finish an executable edge check"),
            (
                Run { recommendation: RecommendationLabel::NoEdge, ..run() },
                market(),
                "does not recommend an executable side",
            ),
            (run(), closed, "This market is not active"),
            (run(), expired, "This market is not active"),
            (Run { created_at: old, ..run() }, market(), "more than 24 hours old"),
            (Run { confidence: ConfidenceLabel::Low, ..run() }, market(), "confidence is too low"),
            (
                Run { priced_in_risk: Some(PricedInRiskLabel::High), ..run() },
                market(),
                "flags high priced-in risk",
            ),
            (Run { p_low: Some(0.45), ..run() }, market(), "win chance above 50%"),
            (Run { p_low: Some(0.56), ..run() }, market(), "no longer leaves positive edge"),
            (Run { quality: RunQuality::Invalid, ..run() }, market(), "insufficient usable evidence"),
        ] {
            let signal = signal(Some(&run), &market);
            assert_eq!(signal["status"], "no_favorable_setup");
            assert!(signal["reason"].as_str().unwrap().contains(reason), "{signal}");
        }
    }
}
