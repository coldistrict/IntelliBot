//! Which services have a key, and whether each service accepts it.

use std::path::Path;

use ib_core::Settings;
use ib_core::settings::Secret;
use serde_json::{Value, json};

use crate::http::{Http, path_part};

pub fn status(settings: &Settings) -> Value {
    json!({
        "openai_configured": settings.openai_api_key.is_some(),
        "grok_configured": settings.xai_api_key.is_some(),
        "search_configured": settings.tavily_api_key.is_some(),
        "fred_configured": settings.fred_api_key.is_some(),
        "premium_session_available":
            settings.premium_session_state_path.as_ref().is_some_and(|path| Path::new(path).is_file()),
    })
}

/// Read only metadata, which costs nothing. The answer never holds a key or a service's error text.
pub fn check(settings: &Settings) -> Value {
    let http = Http::new(8.0);
    let model_check = |provider, key: &Option<Secret>, base: &str, model: &str| {
        let url = format!("{}/models/{}", base.trim_end_matches('/'), path_part(model));
        let (status, found) = ask(&http, key, &url, Some(model));
        json!({"provider": provider, "status": status, "model": found.as_deref().unwrap_or(model)})
    };
    let search_check = || {
        let url = format!("{}/usage", settings.tavily_base_url);
        let (status, _) = ask(&http, &settings.tavily_api_key, &url, None);
        json!({"provider": "search", "status": status, "model": null})
    };
    std::thread::scope(|scope| {
        let openai = scope.spawn(|| {
            model_check("openai", &settings.openai_api_key, &settings.openai_base_url, &settings.openai_model)
        });
        let grok = scope.spawn(|| {
            model_check("grok", &settings.xai_api_key, &settings.xai_base_url, &settings.xai_social_model)
        });
        let search = search_check();
        json!([openai.join().unwrap_or_default(), grok.join().unwrap_or_default(), search])
    })
}

/// The status, and the full name of the model when the service knows it.
fn ask(http: &Http, key: &Option<Secret>, url: &str, model: Option<&str>) -> (&'static str, Option<String>) {
    let Some(key) = key else { return ("not_configured", None) };
    let Ok(reply) = http.get(url, &[], Some(key)) else { return ("unavailable", None) };
    let status = match reply.status {
        401 => "rejected",
        403 | 429 => "limited",
        404 if model.is_some() => "model_missing",
        200..=299 => {
            let body = reply.json().unwrap_or_default();
            return match (model, body["id"].as_str()) {
                (Some(_), Some(id)) => ("accepted", Some(id.to_string())),
                (None, _) if body.get("account").or(body.get("key")).is_some() => ("accepted", None),
                _ => ("unavailable", None),
            };
        }
        _ => "unavailable",
    };
    (status, None)
}
