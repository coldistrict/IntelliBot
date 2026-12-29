//! Answers to `markets.*`.

use ib_core::params::Params;
use ib_core::rows::Market;
use ib_core::{Error, Result, Session, fields};
use serde_json::{Value, json};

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
