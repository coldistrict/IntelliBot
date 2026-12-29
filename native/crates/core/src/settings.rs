//! Settings from, in order: the app (Keychain keys), the environment, the `.env` file, defaults.

use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Settings {
    /// Empty when nothing names a database. Guessing one could open the wrong research.
    pub database_url: String,
    pub openai_api_key: Option<Secret>,
    pub xai_api_key: Option<Secret>,
    pub openai_admin_api_key: Option<Secret>,
    pub openai_monthly_budget_usd: Option<f64>,
    pub xai_management_api_key: Option<Secret>,
    pub xai_team_id: Option<String>,
    pub tavily_api_key: Option<Secret>,
    pub fred_api_key: Option<Secret>,
    pub openai_base_url: String,
    pub xai_base_url: String,
    pub xai_management_base_url: String,
    pub tavily_base_url: String,
    pub openai_model: String,
    pub openai_input_usd_per_million: f64,
    pub openai_cached_usd_per_million: f64,
    pub openai_output_usd_per_million: f64,
    pub xai_social_model: String,
    pub llm_timeout_seconds: f64,
    pub polymarket_gamma_base_url: String,
    pub polymarket_data_base_url: String,
    pub premium_session_state_path: Option<String>,
    pub outcome_refresh_enabled: bool,
    pub outcome_refresh_interval_minutes: u64,
    pub outcome_refresh_cooldown_seconds: u64,
    pub outcome_refresh_startup_retry_seconds: u64,
    pub max_run_calls: i64,
    pub max_run_tokens: i64,
    pub max_run_cost_usd: f64,
    pub max_run_wall_seconds: i64,
    pub fred_base_url: String,
    /// Where the daily copies of the database go. Without it, none are made.
    pub backup_folder: Option<String>,
    pub second_backup_folder: Option<String>,
}

/// An API key. Printing it for debugging never shows the value.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

impl Settings {
    /// `overrides` wins over everything else. A missing file counts as empty.
    pub fn load(overrides: &HashMap<String, String>, file: Option<&Path>) -> Self {
        let text = file.and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
        let file = parse_env_file(&text);
        Self::from_source(|name| {
            overrides
                .get(name)
                .cloned()
                .or_else(|| std::env::var(name).ok())
                .or_else(|| file.get(name).cloned())
        })
    }

    pub fn from_source(find: impl Fn(&str) -> Option<String>) -> Self {
        let optional = |name: &str| find(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let text = |name: &str, default: &str| optional(name).unwrap_or_else(|| default.to_string());
        let secret = |name: &str| optional(name).map(Secret);
        let price = |name: &str, default: f64| {
            number(optional(name), default, |value: &f64| value.is_finite() && *value >= 0.0)
        };
        Self {
            database_url: text("DATABASE_URL", ""),
            openai_api_key: secret("OPENAI_API_KEY"),
            xai_api_key: secret("XAI_API_KEY"),
            openai_admin_api_key: secret("OPENAI_ADMIN_API_KEY"),
            openai_monthly_budget_usd: optional("OPENAI_MONTHLY_BUDGET_USD").and_then(|v| v.parse().ok()),
            xai_management_api_key: secret("XAI_MANAGEMENT_API_KEY"),
            xai_team_id: optional("XAI_TEAM_ID"),
            tavily_api_key: secret("TAVILY_API_KEY"),
            fred_api_key: secret("FRED_API_KEY"),
            openai_base_url: text("OPENAI_BASE_URL", "https://api.openai.com/v1"),
            xai_base_url: text("XAI_BASE_URL", "https://api.x.ai/v1"),
            xai_management_base_url: text("XAI_MANAGEMENT_BASE_URL", "https://management-api.x.ai"),
            tavily_base_url: text("TAVILY_BASE_URL", "https://api.tavily.com"),
            openai_model: text("OPENAI_MODEL", "gpt-6.2-sol"),
            openai_input_usd_per_million: price("OPENAI_INPUT_USD_PER_MILLION", 2.0),
            openai_cached_usd_per_million: price("OPENAI_CACHED_USD_PER_MILLION", 0.1),
            openai_output_usd_per_million: price("OPENAI_OUTPUT_USD_PER_MILLION", 10.0),
            xai_social_model: optional("XAI_SOCIAL_MODEL")
                .or_else(|| optional("XAI_MODEL"))
                .unwrap_or_else(|| "grok-4.7".into()),
            llm_timeout_seconds: number(optional("LLM_TIMEOUT_SECONDS"), 45.0, |v| *v > 0.0),
            polymarket_gamma_base_url: text("POLYMARKET_GAMMA_BASE_URL", "https://gamma-api.polymarket.com"),
            polymarket_data_base_url: text("POLYMARKET_DATA_BASE_URL", "https://data-api.polymarket.com/v2"),
            premium_session_state_path: optional("PREMIUM_SESSION_STATE_PATH"),
            outcome_refresh_enabled: !matches!(
                text("OUTCOME_REFRESH_ENABLED", "true").to_lowercase().as_str(),
                "false" | "0" | "no" | "off" | "f" | "n"
            ),
            outcome_refresh_interval_minutes: number(optional("OUTCOME_REFRESH_INTERVAL_MINUTES"), 60, |v| {
                *v > 0
            }),
            outcome_refresh_cooldown_seconds: number(
                optional("OUTCOME_REFRESH_COOLDOWN_SECONDS"),
                30,
                |_| true,
            ),
            outcome_refresh_startup_retry_seconds: number(
                optional("OUTCOME_REFRESH_STARTUP_RETRY_SECONDS"),
                15,
                |_| true,
            ),
            max_run_calls: number(optional("MAX_RUN_CALLS"), 200, |_| true),
            max_run_tokens: number(optional("MAX_RUN_TOKENS"), 500_000, |_| true),
            max_run_cost_usd: number(optional("MAX_RUN_COST_USD"), 5.0, |v: &f64| !v.is_nan()),
            max_run_wall_seconds: number(optional("MAX_RUN_WALL_SECONDS"), 600, |_| true),
            fred_base_url: text("FRED_BASE_URL", "https://api.stlouisfed.org/fred"),
            backup_folder: optional("BACKUP_FOLDER"),
            second_backup_folder: optional("SECOND_BACKUP_FOLDER"),
        }
    }
}

/// An unreadable number falls back to the default, so a typo cannot lift a spending limit.
fn number<T: std::str::FromStr>(value: Option<String>, default: T, valid: impl Fn(&T) -> bool) -> T {
    value.and_then(|text| text.parse().ok()).filter(valid).unwrap_or(default)
}

fn parse_env_file(text: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else { continue };
        if name.starts_with('#') {
            continue;
        }
        let value = value.trim();
        let quoted = ['"', '\''].into_iter().find_map(|quote| {
            value.strip_prefix(quote).and_then(|rest| rest.split_once(quote)).map(|(inside, _)| inside)
        });
        let value = quoted.unwrap_or_else(|| {
            if value.starts_with('#') { "" } else { value.split(" #").next().unwrap_or_default().trim() }
        });
        values.insert(name.trim().to_uppercase(), value.to_string());
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_env_file_is_read_like_python_reads_it() {
        let file = parse_env_file(
            "# note\nAPP_NAME=\"Polymarket Copilot v1\"\nexport A='x # y'\nB=1 # one\nEMPTY=\nurl=a=b\n",
        );
        assert_eq!(file["APP_NAME"], "Polymarket Copilot v1");
        assert_eq!(file["A"], "x # y");
        assert_eq!(file["B"], "1");
        assert_eq!(file["EMPTY"], "");
        assert_eq!(file["URL"], "a=b");
    }

    #[test]
    fn blank_keys_are_missing_and_bad_limits_keep_the_default() {
        let settings = Settings::from_source(|name| match name {
            "OPENAI_API_KEY" => Some("  ".into()),
            "XAI_API_KEY" => Some("dummy".into()),
            "XAI_MODEL" => Some("older-name".into()),
            "MAX_RUN_COST_USD" => Some("five".into()),
            "OPENAI_INPUT_USD_PER_MILLION" => Some("-1".into()),
            _ => None,
        });
        assert_eq!(settings.openai_api_key, None);
        assert_eq!(settings.xai_api_key.as_ref().map(Secret::expose), Some("dummy"));
        assert!(!format!("{settings:?}").contains("dummy"));
        assert_eq!(settings.xai_social_model, "older-name");
        assert_eq!(settings.max_run_cost_usd, 5.0);
        assert_eq!(settings.openai_input_usd_per_million, 2.0);
    }
}
