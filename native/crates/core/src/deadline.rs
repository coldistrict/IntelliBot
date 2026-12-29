use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::py;

/// Extra uncertainty for a close deadline. Scoring and the audit both use it.
pub struct Horizon {
    pub amount: f64,
    pub band: &'static str,
    pub days_remaining: f64,
}

pub fn horizon(deadline: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<Horizon> {
    let left = deadline? - now;
    let seconds = left.num_microseconds().map_or(left.num_seconds() as f64, |us| us as f64 / 1e6);
    let days = (seconds / 86400.0).max(0.0);
    let (amount, band) = if days <= 7.0 {
        (0.06, "event_window")
    } else if days <= 45.0 {
        (0.03, "near_term")
    } else if days <= 180.0 {
        (0.01, "medium_term")
    } else {
        (0.0, "long_horizon")
    };
    Some(Horizon { amount, band, days_remaining: py::round(days, 2) })
}

impl Horizon {
    pub fn json(&self) -> Value {
        json!({
            "key": "deadline_horizon",
            "label": "Deadline horizon",
            "amount": self.amount,
            "band": self.band,
            "days_remaining": self.days_remaining,
            "note": "Short event windows widen the range because timing and final-resolution risk concentrate near the deadline.",
        })
    }
}
