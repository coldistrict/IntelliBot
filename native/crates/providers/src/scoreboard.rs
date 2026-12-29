//! How published forecasts compare with what happened.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Utc};
use ib_core::drafts::BLIND_PROMPT_VERSION;
use ib_core::enums::*;
use ib_core::values::ToJson;
use ib_core::{Result, Session, py};
use serde_json::{Value, json};

use crate::values::sum;

const VIRTUAL_STAKE: f64 = 100.0;
const MIN_EXECUTABLE_PRICE: f64 = 0.001;
const BUCKETS: [(&str, f64, f64); 5] = [
    ("0-20%", 0.0, 0.2),
    ("20-40%", 0.2, 0.4),
    ("40-60%", 0.4, 0.6),
    ("60-80%", 0.6, 0.8),
    ("80-100%", 0.8, 1.0),
];
const MAX_TABLE_ROWS: usize = 200;

/// A forecast whose market has resolved, with its scores.
struct Resolved {
    p_hat: Option<f64>,
    yes: bool,
    template: TemplateKey,
    confidence: ConfidenceLabel,
    model: Option<f64>,
    market: Option<f64>,
    hit: Option<bool>,
    pnl: Option<f64>,
    user_before: Option<f64>,
    user_after: Option<f64>,
    blind: Option<f64>,
    current_blind: bool,
    json: Value,
}

pub fn build(s: &mut Session) -> Result<Value> {
    let rows = s.query(
        "SELECT f.p_hat, f.market_mid_prob, f.blind_p_hat, f.is_repeat, f.quality_state, f.market_id,
                f.prompt_versions_json ->> 'blind_probability' AS blind_version,
                r.request_id, r.id AS run_id, r.template_selected, r.recommendation_label,
                r.confidence_label, r.yes_exec_price, r.no_exec_price,
                m.title, m.expiry_at, m.resolved_outcome, m.resolved_at,
                (SELECT j.payload_json FROM journal_events j
                 WHERE j.analysis_run_id = r.id AND j.event_type = 'before'
                 ORDER BY j.created_at DESC, j.id DESC LIMIT 1) AS before,
                (SELECT j.payload_json FROM journal_events j
                 WHERE j.analysis_run_id = r.id AND j.event_type = 'after'
                 ORDER BY j.created_at DESC, j.id DESC LIMIT 1) AS after
         FROM published_forecasts f JOIN analysis_runs r ON r.id = f.analysis_run_id
         LEFT JOIN markets m ON m.id = f.market_id
         WHERE f.quality_state IN ('clean', 'warning') ORDER BY f.id DESC",
        &[],
    )?;
    let unknown: i64 = s
        .query_one(
            "SELECT (SELECT count(*) FROM analysis_runs) - count(*) \
             FILTER (WHERE quality_state IN ('clean', 'warning')) FROM published_forecasts",
            &[],
        )?
        .get(0);

    let mut resolved = Vec::new();
    let mut pending = Vec::new();
    let mut unlinked = 0;
    let mut markets = HashSet::new();
    let mut repeats = 0;
    for row in &rows {
        repeats += usize::from(row.try_get::<_, bool>("is_repeat")?);
        markets.extend(row.try_get::<_, Option<i32>>("market_id")?);
        let Some(title) = row.try_get::<_, Option<String>>("title")? else {
            unlinked += 1;
            continue;
        };
        match row.try_get::<_, Option<String>>("resolved_outcome")?.as_deref() {
            Some("yes") => resolved.push(score(row, title, true)?),
            Some("no") => resolved.push(score(row, title, false)?),
            _ => pending.push(waiting(row, title)?),
        }
    }

    let mut summary = summary(&resolved);
    summary["pending_runs"] = pending.len().into();
    summary["unlinked_runs"] = unlinked.into();
    summary["distinct_markets"] = markets.len().into();
    summary["published_forecasts"] = rows.len().into();
    summary["repeated_forecasts"] = repeats.into();
    summary["unknown_forecasts"] = unknown.into();
    pending.truncate(MAX_TABLE_ROWS);
    Ok(json!({
        "summary": summary,
        "buckets": buckets(&resolved),
        "template_slices": slices(&resolved, |row| row.template.as_str()),
        "confidence_slices": slices(&resolved, |row| row.confidence.as_str()),
        "resolved": resolved.iter().take(MAX_TABLE_ROWS).map(|row| &row.json).collect::<Vec<_>>(),
        "pending": pending,
    }))
}

fn waiting(row: &postgres::Row, title: String) -> Result<Value> {
    let expiry: Option<DateTime<Utc>> = row.try_get("expiry_at")?;
    Ok(json!({
        "analysis_request_id": row.try_get::<_, i32>("request_id")?,
        "analysis_run_id": row.try_get::<_, i32>("run_id")?,
        "title": title,
        "p_hat": row.try_get::<_, Option<f64>>("p_hat")?,
        "recommendation_label": row.try_get::<_, RecommendationLabel>("recommendation_label")?,
        "market_expiry_at": expiry.to_json(),
        "is_repeat": row.try_get::<_, bool>("is_repeat")?,
        "quality_state": row.try_get::<_, RunQuality>("quality_state")?,
        "expired_unresolved": expiry.is_some_and(|expiry| expiry < py::now()),
    }))
}

fn score(row: &postgres::Row, title: String, yes: bool) -> Result<Resolved> {
    let outcome = if yes { 1.0 } else { 0.0 };
    let brier = |probability: f64| round_score((probability - outcome) * (probability - outcome));
    let p_hat: Option<f64> = row.try_get("p_hat")?;
    let market_mid: Option<f64> = row.try_get("market_mid_prob")?;
    let blind = row.try_get::<_, Option<f64>>("blind_p_hat")?.map(brier);
    let blind_version = row.try_get::<_, Option<String>>("blind_version")?.filter(|_| blind.is_some());
    let journal = |column: &str| row.try_get::<_, Option<Value>>(column).map(Option::unwrap_or_default);
    let user_before = journal("before")?["prior_probability"].as_f64().map(brier);
    let user_after = match journal("after")?["decision"].as_str() {
        Some("yes") => Some(brier(1.0)),
        Some("no") => Some(brier(0.0)),
        _ => None,
    };
    let (model, market) = (p_hat.map(brier), market_mid.map(brier));
    let hit = p_hat.filter(|p| *p != 0.5).map(|p| (p > 0.5) == yes);

    let recommendation: RecommendationLabel = row.try_get("recommendation_label")?;
    let trade = match recommendation {
        RecommendationLabel::LeanYes => Some(("yes", row.try_get("yes_exec_price")?, yes)),
        RecommendationLabel::LeanNo => Some(("no", row.try_get("no_exec_price")?, !yes)),
        _ => None,
    };
    let trade = trade.and_then(|(side, price, won): (_, Option<f64>, _)| {
        let price = price.filter(|price| (MIN_EXECUTABLE_PRICE..1.0).contains(price))?;
        let payout = if won { VIRTUAL_STAKE / price } else { 0.0 };
        Some((side, price, py::round(payout - VIRTUAL_STAKE, 2)))
    });
    let template: TemplateKey = row.try_get("template_selected")?;
    let confidence: ConfidenceLabel = row.try_get("confidence_label")?;
    let pnl = trade.map(|(_, _, pnl)| pnl);
    Ok(Resolved {
        json: json!({
            "analysis_request_id": row.try_get::<_, i32>("request_id")?,
            "analysis_run_id": row.try_get::<_, i32>("run_id")?,
            "title": title,
            "template": template,
            "recommendation_label": recommendation,
            "confidence_label": confidence,
            "p_hat": p_hat,
            "market_mid_prob": market_mid,
            "outcome": if yes { "yes" } else { "no" },
            "resolved_at": row.try_get::<_, Option<DateTime<Utc>>>("resolved_at")?.to_json(),
            "model_brier": model,
            "market_brier": market,
            "direction_hit": hit,
            "trade_side": trade.map(|(side, _, _)| side),
            "trade_entry_price": trade.map(|(_, price, _)| price),
            "trade_pnl": pnl,
            "is_repeat": row.try_get::<_, bool>("is_repeat")?,
            "quality_state": row.try_get::<_, RunQuality>("quality_state")?,
            "user_before_brier": user_before,
            "user_after_brier": user_after,
            "blind_brier": blind,
            "blind_prompt_version": blind_version,
        }),
        p_hat,
        yes,
        template,
        confidence,
        model,
        market,
        hit,
        pnl,
        user_before,
        user_after,
        blind,
        // Averages from different blind-read versions are not comparable.
        current_blind: blind_version.as_deref() == Some(BLIND_PROMPT_VERSION),
    })
}

fn summary(rows: &[Resolved]) -> Value {
    let pick = |field: fn(&Resolved) -> Option<f64>| rows.iter().filter_map(field).collect::<Vec<_>>();
    let model = pick(|row| row.model);
    let market = pick(|row| row.market);
    let both: Vec<_> = rows.iter().filter_map(|row| Some((row.model?, row.market?))).collect();
    let hits: Vec<_> = rows.iter().filter_map(|row| row.hit).collect();
    let trades = pick(|row| row.pnl);
    let before = pick(|row| row.user_before);
    let after = pick(|row| row.user_after);
    let blind = pick(|row| row.blind.filter(|_| row.current_blind));
    let earlier_blind = pick(|row| row.blind.filter(|_| !row.current_blind));
    let total_pnl = py::round(sum(trades.iter().copied()), 2);
    let roi = py::round(total_pnl / (VIRTUAL_STAKE * trades.len() as f64), 4);
    json!({
        "resolved_runs": rows.len(),
        "scored_runs": model.len(),
        "avg_model_brier": average(&model),
        "avg_market_brier": average(&market),
        "head_to_head_runs": both.len(),
        "head_to_head_model_brier": average(&both.iter().map(|(model, _)| *model).collect::<Vec<_>>()),
        "head_to_head_market_brier": average(&both.iter().map(|(_, market)| *market).collect::<Vec<_>>()),
        "model_beats_market_rate": rate(both.iter().map(|(model, market)| model < market)),
        "direction_calls": hits.len(),
        "direction_hit_rate": rate(hits.iter().copied()),
        "trade_count": trades.len(),
        "trade_wins": trades.iter().filter(|pnl| **pnl > 0.0).count(),
        "total_pnl": total_pnl,
        "roi_per_trade": (!trades.is_empty()).then_some(roi),
        "user_before_runs": before.len(),
        "avg_user_before_brier": average(&before),
        "user_after_runs": after.len(),
        "avg_user_after_brier": average(&after),
        "blind_runs": blind.len(),
        "avg_blind_brier": average(&blind),
        "earlier_blind_runs": earlier_blind.len(),
        "avg_earlier_blind_brier": average(&earlier_blind),
    })
}

fn buckets(rows: &[Resolved]) -> Vec<Value> {
    let bucket = |&(label, lower, upper): &(&str, f64, f64)| {
        let inside = |p: f64| (lower..upper).contains(&p) || (upper == 1.0 && p == 1.0);
        let rows: Vec<_> =
            rows.iter().filter_map(|row| Some((row.p_hat.filter(|p| inside(*p))?, row.yes))).collect();
        json!({
            "label": label,
            "lower": lower,
            "upper": upper,
            "count": rows.len(),
            "avg_p_hat": average(&rows.iter().map(|(p, _)| *p).collect::<Vec<_>>()),
            "actual_yes_rate": rate(rows.iter().map(|(_, yes)| *yes)),
        })
    };
    BUCKETS.iter().map(bucket).collect()
}

fn slices(rows: &[Resolved], key: fn(&Resolved) -> &'static str) -> Vec<Value> {
    let mut groups: BTreeMap<_, Vec<&Resolved>> = BTreeMap::new();
    for row in rows {
        groups.entry(key(row)).or_default().push(row);
    }
    let slice = |(key, rows): (&str, Vec<&Resolved>)| {
        let trades: Vec<_> = rows.iter().filter_map(|row| row.pnl).collect();
        json!({
            "key": key,
            "resolved_runs": rows.len(),
            "avg_model_brier": average(&rows.iter().filter_map(|row| row.model).collect::<Vec<_>>()),
            "direction_hit_rate": rate(rows.iter().filter_map(|row| row.hit)),
            "trades": trades.len(),
            "total_pnl": py::round(sum(trades), 2),
        })
    };
    groups.into_iter().map(slice).collect()
}

fn average(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| round_score(sum(values.iter().copied()) / values.len() as f64))
}

fn rate(hits: impl Iterator<Item = bool>) -> Option<f64> {
    let hits: Vec<bool> = hits.collect();
    let good = hits.iter().filter(|hit| **hit).count();
    (!hits.is_empty()).then(|| py::round(good as f64 / hits.len() as f64, 4))
}

/// Four decimals, but a very small score stays above zero.
fn round_score(value: f64) -> f64 {
    if 0.0 < value && value < 0.001 { value } else { py::round(value, 4) }
}
