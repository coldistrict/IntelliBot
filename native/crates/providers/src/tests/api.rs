use std::sync::Arc;
use std::time::Duration;

use chrono::TimeDelta;
use ib_core::enums::*;
use ib_core::ports::MarketRecord;
use ib_core::rows::{Market, Recommendation, Snapshot};
use ib_core::testing::TestDb;
use ib_core::{Error, py};
use serde_json::{Value, json};

use super::polymarket::market;
use super::{seed, server::Server};
use crate::{Api, signals};

fn api(db: &TestDb, server: &Server) -> Arc<Api> {
    Arc::new(Api::new(server.settings(&[]), db.database.clone()))
}

fn ask(api: &Api, method: &str, params: Value) -> Value {
    api.call(method, &params).unwrap().unwrap()
}

/// The status of a refused request.
fn refused(api: &Api, method: &str, params: Value) -> u16 {
    match api.call(method, &params).unwrap() {
        Err(Error::Api { status, .. }) => status,
        other => panic!("{method} {params}: {other:?}"),
    }
}

#[test]
fn discovery_shows_live_markets_with_their_research_signal() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let saved = seed::market(s, "filing", None);
    let run = seed::forecast(s, Some(&saved), |run, _| {
        run.recommendation_label = RecommendationLabel::LeanYes;
        (run.p_hat, run.p_low, run.p_high) = (Some(0.68), Some(0.6), Some(0.74));
    });
    let mut recommendation = Recommendation {
        id: 0,
        analysis_run_id: run.id,
        recommendation_label: RecommendationLabel::LeanYes,
        confidence_label: ConfidenceLabel::Medium,
        edge_yes: Some(0.15),
        edge_no: Some(-0.35),
        rationale_json: json!({}),
        created_at: py::now(),
    };
    recommendation.insert(s).unwrap();
    s.commit().unwrap();
    let rows = json!([market(json!({"id": "filing", "bestAsk": 0.43})), market(json!({"id": "new"}))]);
    let server = Server::new(move |_| (200, json!({"markets": rows, "next_cursor": "abc"})));
    let api = api(&db, &server);

    let page = ask(&api, "markets.discover", json!({"limit": 2, "cursor": "0.gamma-1"}));
    assert_eq!((&page["total"], &page["has_more"]), (&json!(2), &json!(true)));
    assert_eq!(page["next_cursor"], "0.abc");
    let signal = &page["items"][0]["research_edge_signal"];
    assert_eq!((&signal["status"], &signal["side"]), (&json!("favorable"), &json!("yes")));
    assert_eq!((&signal["live_price"], &signal["edge_after_buffer"]), (&json!(0.43), &json!(0.15)));
    assert_eq!(signal["analysis_id"], run.request_id);
    assert_eq!(page["items"][1]["research_edge_signal"]["status"], "analysis_needed");

    let two_days_ago = py::now() - TimeDelta::days(2);
    s.execute("UPDATE analysis_runs SET created_at = $1", &[&two_days_ago]).unwrap();
    s.commit().unwrap();
    let page = ask(&api, "markets.discover", json!({"limit": 2}));
    let reason = &page["items"][0]["research_edge_signal"]["reason"];
    assert_eq!(reason, "The latest research is more than 24 hours old. Refresh it before acting.");

    for wrong in [json!({"cursor": "not-a-cursor"}), json!({"view": "best"}), json!({"limit": 71})] {
        assert_eq!(refused(&api, "markets.discover", wrong), 422);
    }
    let unnamed = signals::for_records(s, &[MarketRecord::default()]).unwrap();
    assert_eq!(unnamed[0]["status"], "analysis_needed");
}

#[test]
fn markets_worth_researching_are_open_questions_that_end_soon() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let saved = seed::market(s, "analyzed", None);
    seed::forecast(s, Some(&saved), |_, _| {});
    s.commit().unwrap();
    let day = |days: i64| py::isoformat(py::now() + TimeDelta::days(days));
    let row = |id: &str, event: &str, changes: Value| {
        let mut row = market(json!({
            "id": id, "events": [{"slug": event}], "endDate": day(9), "liquidityNum": 9000, "volume24hr": 10,
        }));
        row.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        row
    };
    let economy = json!([
        row("late", "a", json!({"endDate": day(20)})),
        row("busy", "b", json!({"volume24hr": 50})),
        row("quiet", "b", json!({})),
        // The analyzed market itself is not in the list any more.
        row("same event", "analyzed", json!({"volume24hr": 99})),
        row("settled", "d", json!({"bestBid": 0.93, "bestAsk": 0.95})),
        row("wide", "e", json!({"bestBid": 0.40, "bestAsk": 0.47})),
        row("thin", "f", json!({"liquidityNum": 4000})),
        row("too late", "g", json!({"endDate": day(31)})),
        row("too soon", "h", json!({"endDate": day(2)})),
        row("teams", "i", json!({"outcomes": ["Spain", "France"]})),
        row("posts", "j", json!({"tags": [{"slug": "politics"}, {"slug": "tweets-markets"}]})),
        row("no price", "k", json!({"bestBid": null})),
    ]);
    let world = json!([row("busy", "b", json!({})), row("abroad", "l", json!({"endDate": day(4)}))]);
    let server = Server::new(move |asked| {
        let rows = match asked.query["tag_id"].as_str() {
            "100328" => &economy,
            "100265" => &world,
            _ => &Value::Null,
        };
        (
            200,
            json!({"markets": if rows.is_null() { json!([]) } else { rows.clone() }, "next_cursor": "more"}),
        )
    });
    let live = api(&db, &server);
    let ask_for =
        |topics: &str| ask(&live, "markets.discover", json!({"view": "worth_researching", "topics": topics}));

    let page = ask_for("world,economy");
    let found: Vec<_> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (&item["polymarket_id"], &item["category"]))
        .collect();
    let expected = [("abroad", "World"), ("busy", "Economy"), ("late", "Economy")]
        .map(|(id, topic)| (json!(id), json!(topic)));
    assert_eq!(found, expected.iter().map(|(id, topic)| (id, topic)).collect::<Vec<_>>());
    assert_eq!((&page["has_more"], &page["next_cursor"]), (&json!(false), &Value::Null));
    let asked = server.asked();
    assert_eq!(asked.len(), 4);
    assert_eq!(
        (asked[0].query["liquidity_num_min"].as_str(), asked[0].query["order"].as_str()),
        ("5000", "volume24hr")
    );

    assert_eq!(ask_for("")["total"], 0);
    assert_eq!(server.asked().len(), 4);
    for wrong in [json!({"topics": "weather"}), json!({})] {
        let mut wrong = wrong;
        wrong["view"] = json!("worth_researching");
        assert_eq!(refused(&live, "markets.discover", wrong), 422);
    }
    // One topic that cannot be read must not look like a topic without markets.
    let broken = Server::new(|asked| {
        if asked.query["tag_id"] == "2" { (404, json!({})) } else { (200, json!({"markets": []})) }
    });
    let wrong = json!({"view": "worth_researching", "topics": "economy,politics"});
    assert_eq!(refused(&api(&db, &broken), "markets.discover", wrong), 502);
}

#[test]
fn a_saved_market_is_shown_while_the_feed_is_down() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    seed::market(s, "fed-cut", None);
    s.commit().unwrap();
    let api = api(&db, &Server::new(|_| (404, json!({}))));
    let found = ask(&api, "markets.remote", json!({"polymarket_id": "fed-cut"}));
    assert_eq!((&found["title"], &found["status"]), (&json!("Market fed-cut"), &json!("cached")));
    assert!(found["cached_at"].is_string());
    assert_eq!(refused(&api, "markets.remote", json!({"polymarket_id": "other"})), 404);
    assert_eq!(refused(&api, "markets.discover", json!({})), 502);
}

#[test]
fn price_history_checks_its_input_and_reports_an_outage() {
    let db = TestDb::new();
    let server = Server::new(|asked| match asked.query["token_id"].as_str() {
        "404" => (404, json!({})),
        _ => (200, json!({"data": [{"timestamp": 60, "price": 0.65}]})),
    });
    let api = api(&db, &server);
    let points = ask(&api, "markets.history", json!({"token_id": "123", "interval": "1d"}));
    assert_eq!(points, json!([{"observed_at": "1970-01-01T00:01:00Z", "price": 0.65}]));
    assert_eq!(refused(&api, "markets.history", json!({"token_id": "123", "interval": "bad"})), 422);
    assert_eq!(refused(&api, "markets.history", json!({"token_id": "abc"})), 422);
    assert_eq!(refused(&api, "markets.history", json!({"token_id": "404"})), 502);
}

#[test]
fn link_candidates_are_ranked_with_their_lead_over_the_next() {
    let db = TestDb::new();
    let titled = |id: &str, title: &str| market(json!({"id": id, "question": title}));
    let rows =
        json!([titled("7", "Will the Fed cut by July 2027?"), titled("6", "Will the Fed cut by June 2027?")]);
    let api = api(&db, &Server::new(move |_| (200, json!({"markets": rows}))));
    let found =
        ask(&api, "markets.link_candidates", json!({"custom_claim": "Will the Fed cut by June 2027?"}));
    assert_eq!(found["auto_link"], true);
    let candidates = found["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 2);
    assert_eq!((&candidates[0]["market_id"], &candidates[1]["market_id"]), (&json!("6"), &json!("7")));
    let (first, second) =
        (candidates[0]["score"].as_f64().unwrap(), candidates[1]["score"].as_f64().unwrap());
    assert_eq!(candidates[0]["margin"], py::round(first - second, 4));
    assert_eq!(candidates[1]["margin"], second);
    assert_eq!(refused(&api, "markets.link_candidates", json!({"custom_claim": "Fed?"})), 422);
}

/// The app reads exactly these fields, see `showsWhichServicesHaveAKey` in `app-tests/OtherTests.swift`.
#[test]
fn the_provider_status_tells_which_keys_exist() {
    let db = TestDb::new();
    let settings = Server::new(|_| (404, json!({}))).settings(&[("FRED_API_KEY", "")]);
    assert_eq!(
        ask(&Api::new(settings, db.database.clone()), "providers.status", json!({})),
        json!({
            "openai_configured": true, "grok_configured": true, "search_configured": true, "fred_configured": false,
        })
    );
}

#[test]
fn a_connection_check_returns_only_a_status_and_a_model() {
    let db = TestDb::new();
    let server = Server::new(|asked| {
        assert_eq!(asked.headers["authorization"], "Bearer dummy-key");
        match asked.path.as_str() {
            "/models/gpt%2Ftest" => (401, json!({"message": "dummy-key"})),
            "/models/grok-4.7" => (200, json!({"id": "resolved-alias"})),
            _ => (429, json!({})),
        }
    });
    let check = |more: &[(&str, &str)]| {
        ask(&Api::new(server.settings(more), db.database.clone()), "providers.check", json!({}))
    };
    assert_eq!(
        check(&[("OPENAI_MODEL", "gpt/test")]),
        json!([
            {"provider": "openai", "status": "rejected", "model": "gpt/test"},
            {"provider": "grok", "status": "accepted", "model": "resolved-alias"},
            {"provider": "search", "status": "limited", "model": null},
        ])
    );
    let blank = check(&[("OPENAI_API_KEY", ""), ("XAI_API_KEY", ""), ("TAVILY_API_KEY", "")]);
    assert!(blank.as_array().unwrap().iter().all(|row| row["status"] == "not_configured"));
    assert_eq!(server.asked().len(), 3);
}

#[test]
fn an_outcome_check_closes_resolved_markets_once() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    for id in ["111", "222", "333"] {
        let market = seed::market(s, id, None);
        seed::forecast(s, Some(&market), |_, _| {});
    }
    seed::market(s, "never analyzed", None);
    s.commit().unwrap();
    let server = Server::new(|asked| match asked.path.as_str() {
        "/markets/111" => {
            let closed =
                json!({"id": "111", "closed": true, "outcomePrices": [1, 0], "closedTime": "2026-06-01"});
            (200, market(closed))
        }
        "/markets/222" => (200, market(json!({"id": "222"}))),
        _ => (404, json!({})),
    });
    let api = api(&db, &server);
    let summary = |checked, resolved| json!({"markets_checked": checked, "newly_resolved": resolved, "still_open": 1, "lookup_failures": 1});
    assert_eq!(ask(&api, "calibration.refresh", json!({})), summary(3, 1));
    // A second check has one market fewer to ask about.
    assert_eq!(ask(&api, "calibration.refresh", json!({})), summary(2, 0));
    // The hourly check respects the pause after the last one and repeats its result.
    assert_eq!(api.refresh_outcomes(false).unwrap().json(), summary(2, 0));
    assert_eq!(server.asked().len(), 5);

    let resolved = Market::select(s, "WHERE resolved_outcome IS NOT NULL", &[]).unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!((resolved[0].polymarket_id.as_str(), resolved[0].status.as_deref()), ("111", Some("closed")));
    assert_eq!(resolved[0].resolved_at, py::parse_time("2026-06-01"));
    let snapshots = Snapshot::select(s, "", &[]).unwrap();
    assert_eq!(snapshots.len(), 1);
    assert_eq!((snapshots[0].outcome.as_deref(), snapshots[0].midpoint_yes), (Some("yes"), Some(1.0)));
}

#[test]
fn outcomes_are_checked_in_the_background_from_the_start() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let saved = seed::market(s, "111", None);
    seed::forecast(s, Some(&saved), |_, _| {});
    s.commit().unwrap();
    let server =
        Server::new(|_| (200, market(json!({"id": "111", "closed": true, "outcomePrices": [0, 1]}))));
    let api = api(&db, &server);
    api.start_outcome_refresh();
    let resolved = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        let outcome = Market::find(s, saved.id).unwrap().unwrap().resolved_outcome;
        s.rollback().unwrap();
        outcome.as_deref() == Some("no")
    });
    assert!(resolved);
}
