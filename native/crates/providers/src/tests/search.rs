use chrono::{TimeZone, Utc};
use ib_core::enums::SourceTier;
use ib_core::ports::{RetrievalLane, SearchClient};
use serde_json::json;

use super::{seed, server::Server};
use crate::search::{Fred, Tavily};

#[test]
fn a_search_asks_for_dates_and_reads_each_result() {
    let server = Server::new(|_| {
        let result =
            |url: &str, date| json!({"url": url, "content": "Body", "published_date": date, "score": 0.5});
        let results = json!([
            result("https://www.wsj.com/a", json!("Tue, 11 Mar 2025 17:00:00 GMT")),
            result("https://www.reuters.com/world", json!("2025-03-11T17:00:00Z")),
            result("https://home.treasury.gov/x", json!("2025-03-11")),
            result("https://www.cfr.org/x", json!("last week")),
            {"url": "https://example.com/empty", "content": ""},
            result("https://example.com/sixth", json!(null)),
        ]);
        (200, json!({"results": results}))
    });
    let client = Tavily::new(&server.settings(&[]), true);
    let found = client.search("Fed decision", 5, &["sec.gov".into()], "news").unwrap();
    let day = |hour| Some(Utc.with_ymd_and_hms(2025, 3, 11, hour, 0, 0).unwrap());
    let read: Vec<_> = found.iter().map(|s| (s.source_tier, s.is_paywalled, s.published_at)).collect();
    assert_eq!(
        read,
        [
            (SourceTier::PremiumNews, true, day(17)),
            (SourceTier::ReputableNews, false, day(17)),
            (SourceTier::OfficialPrimary, false, day(0)),
            (SourceTier::ExpertAnalysis, false, None),
        ]
    );
    assert_eq!(found[0].metadata_json, json!({"score": 0.5, "favicon": null}));
    let asked = &mut server.asked()[0];
    assert_eq!(asked.headers["authorization"], "Bearer dummy-key");
    let left_out = asked.body.as_object_mut().unwrap().remove("exclude_domains").unwrap();
    let left_out = left_out.as_array().unwrap();
    assert!(left_out.contains(&json!("polymarket.com")) && left_out.contains(&json!("lines.com")));
    assert!(left_out.len() <= 150, "Tavily takes no more");
    assert_eq!(
        asked.body,
        json!({
            "query": "Fed decision", "topic": "news", "max_results": 5, "include_domains": ["sec.gov"],
            "include_answer": false, "search_depth": "advanced", "include_published_date": true,
        })
    );
}

#[test]
fn news_from_everywhere_is_from_the_last_month() {
    let server = Server::new(|_| (200, json!({"results": []})));
    let client = Tavily::new(&server.settings(&[]), true);
    for (domains, topic) in [(vec![], "news"), (vec![], "general"), (vec!["bls.gov".into()], "news")] {
        client.search("q", 20, &domains, topic).unwrap();
    }
    let ranges: Vec<_> = server.asked().iter().map(|asked| asked.body["time_range"].clone()).collect();
    assert_eq!(ranges, [json!("month"), json!(null), json!(null)]);
}

#[test]
fn an_outage_is_an_error_but_a_missing_key_is_no_result() {
    let server = Server::new(|_| (503, json!({})));
    let search = |enabled| Tavily::new(&server.settings(&[]), enabled).search("q", 4, &[], "general");
    assert_eq!(search(true).unwrap_err().class(), "HTTPStatusError");
    assert_eq!(search(false).unwrap(), []);
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn fred_reports_the_latest_values_and_keeps_its_key_out_of_errors() {
    let server = Server::in_turn(vec![
        (
            200,
            json!({"observations": [
                {"date": "2026-11-01", "value": "."},
                {"date": "2026-10-01", "value": "4.1"},
                {"date": "2026-09-01", "value": "4.0"},
            ]}),
        ),
        (400, json!({"error": "dummy-key"})),
    ]);
    let fred = Fred::new(&server.settings(&[]), true);
    let question = seed::rule_parse(1, "Will unemployment rise?");
    let found = fred.retrieve(&question).unwrap().remove(0);
    assert_eq!(found.url, "https://fred.stlouisfed.org/series/UNRATE");
    assert_eq!(
        found.excerpt,
        "Official FRED series UNRATE. Latest observation: 2026-10-01 = 4.1. \
         Recent observations: 2026-10-01: 4.1, 2026-09-01: 4.0."
    );
    assert_eq!(found.published_at, Some(Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap()));
    assert_eq!(server.asked()[0].query["api_key"], "dummy-key");
    let error = fred.retrieve(&question).unwrap_err();
    assert_eq!(error.class(), "HTTPStatusError");
    assert!(!format!("{error} {error:?}").contains("dummy-key"));
}
