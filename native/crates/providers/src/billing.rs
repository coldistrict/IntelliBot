//! What OpenAI and xAI charged this month, for accounts with a management key.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, TimeZone, Utc};
use ib_core::db::lock;
use ib_core::settings::Secret;
use ib_core::{Result, Settings, py};
use serde_json::{Value, json};

use crate::http::{Http, Reply};
use crate::values::{sum, truthy};

const OPENAI_DASHBOARD: &str = "https://platform.openai.com/usage";
const XAI_DASHBOARD: &str = "https://console.x.ai/team/default/billing";
const KEEP: Duration = Duration::from_secs(300);

pub struct Billing {
    settings: Arc<Settings>,
    http: Http,
    last: Mutex<Option<(Instant, Value)>>,
}

/// Why a balance is missing: the HTTP status, if the service answered at all.
struct Failure(Option<u16>);

impl Billing {
    pub fn new(settings: Arc<Settings>) -> Self {
        Self { settings, http: Http::new(15.0), last: Mutex::new(None) }
    }

    /// The last answer is kept for five minutes. A second caller waits for the first one's answer.
    pub fn read(&self, refresh: bool) -> Value {
        let mut last = lock(&self.last);
        if let Some((at, answer)) = &*last
            && !refresh
            && at.elapsed() < KEEP
        {
            return answer.clone();
        }
        let now = py::now();
        let answer =
            json!({"openai": self.openai(now), "grok": self.grok(now), "refreshed_at": py::json_time(now)});
        *last = Some((Instant::now(), answer.clone()));
        answer
    }

    fn openai(&self, now: DateTime<Utc>) -> Value {
        let mut item = item("openai", OPENAI_DASHBOARD);
        let Some(key) = &self.settings.openai_admin_api_key else {
            item["message"] = "Add an OpenAI Admin key to read organization costs.".into();
            item["setup_fields"] = json!(["OPENAI_ADMIN_API_KEY", "OPENAI_MONTHLY_BUDGET_USD"]);
            return item;
        };
        let spent = match self.openai_month(key, now) {
            Ok(spent) => spent,
            Err(failure) => return failed(item, "OpenAI", failure),
        };
        item["status"] = "available".into();
        item["spent_month_usd"] = spent.into();
        item["as_of"] = py::json_time(now).into();
        if let Some(budget) = self.settings.openai_monthly_budget_usd {
            let budget = budget.max(0.0);
            item["balance_type"] = "estimated".into();
            item["budget_usd"] = budget.into();
            // Fewer digits than a float holds, so 100 - 12.34 stays 87.66.
            item["remaining_usd"] = py::round((budget - spent).max(0.0), 10).into();
            item["message"] = "Estimated from your monthly budget minus OpenAI costs this month.".into();
        } else {
            item["balance_type"] = "usage_only".into();
            item["message"] =
                "Current-month cost is live. Add a monthly budget to estimate what remains.".into();
            item["setup_fields"] = json!(["OPENAI_MONTHLY_BUDGET_USD"]);
        }
        item
    }

    fn openai_month(&self, key: &Secret, now: DateTime<Utc>) -> std::result::Result<f64, Failure> {
        let start = Utc.with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0).single().unwrap_or(now);
        let url = format!("{}/organization/costs", self.settings.openai_base_url.trim_end_matches('/'));
        let mut query = vec![
            ("start_time", start.timestamp().to_string()),
            ("end_time", now.timestamp().to_string()),
            ("bucket_width", "1d".to_string()),
            ("limit", "31".to_string()),
        ];
        let mut amounts = Vec::new();
        for _ in 0..10 {
            let page = read(self.http.get(&url, &query, Some(key)))?;
            let results = |bucket: &Value| bucket["results"].as_array().cloned().unwrap_or_default();
            for result in page["data"].as_array().into_iter().flatten().flat_map(results) {
                let amount = &result["amount"];
                if amount["currency"].as_str().unwrap_or("usd").eq_ignore_ascii_case("usd") {
                    amounts.push(amount.get("value").map_or(Ok(0.0), money)?);
                }
            }
            if !truthy(&page["has_more"]) || !truthy(&page["next_page"]) {
                break;
            }
            query.retain(|(name, _)| *name != "page");
            query.push(("page", crate::values::text(&page["next_page"])));
        }
        Ok(sum(amounts).max(0.0))
    }

    fn grok(&self, now: DateTime<Utc>) -> Value {
        let mut item = item("grok", XAI_DASHBOARD);
        let (key, team) = (&self.settings.xai_management_api_key, &self.settings.xai_team_id);
        let (Some(key), Some(team)) = (key, team) else {
            let missing = [("XAI_MANAGEMENT_API_KEY", key.is_none()), ("XAI_TEAM_ID", team.is_none())];
            item["message"] = "Add an xAI Management key and Team ID to read prepaid credits.".into();
            item["setup_fields"] =
                missing.iter().filter(|(_, missing)| *missing).map(|(name, _)| *name).collect();
            return item;
        };
        let base = self.settings.xai_management_base_url.trim_end_matches('/');
        let url = format!("{base}/v1/billing/teams/{team}/prepaid/balance");
        let cents = read(self.http.get(&url, &[], Some(key))).and_then(|page| money(&page["total"]["val"]));
        match cents {
            Ok(cents) => {
                item["status"] = "available".into();
                item["balance_type"] = "exact".into();
                // xAI keeps prepaid credit as a negative balance: -1000 means $10.
                item["credit_balance_usd"] = ((-cents).max(0.0) / 100.0).into();
                item["message"] = "Exact prepaid credit balance reported by xAI.".into();
                item["as_of"] = py::json_time(now).into();
                item
            }
            Err(failure) => failed(item, "Grok", failure),
        }
    }
}

fn item(provider: &str, dashboard: &str) -> Value {
    json!({
        "provider": provider,
        "status": "setup_required",
        "balance_type": "unavailable",
        "currency": "USD",
        "credit_balance_usd": null,
        "spent_month_usd": null,
        "budget_usd": null,
        "remaining_usd": null,
        "message": "",
        "setup_fields": [],
        "dashboard_url": dashboard,
        "as_of": null,
    })
}

/// The service's own error text never reaches the screen.
fn failed(mut item: Value, name: &str, Failure(status): Failure) -> Value {
    let status = status.map(|status| format!(" (HTTP {status})")).unwrap_or_default();
    item["status"] = "error".into();
    item["message"] = format!("{name} billing is temporarily unavailable{status}.").into();
    item
}

fn read(reply: Result<Reply>) -> std::result::Result<Value, Failure> {
    let reply = reply.map_err(|_| Failure(None))?;
    if !reply.is_success() {
        return Err(Failure(Some(reply.status)));
    }
    reply.json().map_err(|_| Failure(None))
}

fn money(value: &Value) -> std::result::Result<f64, Failure> {
    let amount = value.as_f64().or_else(|| value.as_str()?.trim().parse().ok());
    amount.filter(|amount| amount.is_finite()).ok_or(Failure(None))
}
