use ib_core::enums::*;
use ib_core::rows::JournalEvent;
use ib_core::testing::TestDb;
use ib_core::{Session, py};
use serde_json::{Value, json};

use super::seed;
use crate::scoreboard::build;

/// Compare the named summary fields.
fn check(board: &Value, expected: Value) {
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&board["summary"][name], value, "{name}");
    }
}

#[test]
fn an_empty_database_gives_an_empty_board() {
    let db = TestDb::new();
    let board = build(&mut db.database.session().unwrap()).unwrap();
    check(
        &board,
        json!({"resolved_runs": 0, "avg_model_brier": null, "direction_calls": 0, "total_pnl": 0.0}),
    );
    assert_eq!((&board["resolved"], &board["pending"]), (&json!([]), &json!([])));
}

#[test]
fn scores_trades_and_counts_add_up() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let won = seed::market(s, "won", Some("yes"));
    let lost = seed::market(s, "lost", Some("no"));
    let open = seed::market(s, "open", None);
    seed::forecast(s, Some(&won), |run, forecast| {
        (run.recommendation_label, run.yes_exec_price) = (RecommendationLabel::LeanYes, Some(0.5));
        (forecast.p_hat, forecast.market_mid_prob) = (Some(0.8), Some(0.5));
    });
    seed::forecast(s, Some(&lost), |run, forecast| {
        (run.recommendation_label, run.yes_exec_price) = (RecommendationLabel::LeanYes, Some(0.4));
        run.template_selected = TemplateKey::LegalCase;
        (forecast.p_hat, forecast.market_mid_prob) = (Some(0.6), Some(0.45));
    });
    seed::forecast(s, Some(&open), |_, forecast| forecast.p_hat = Some(0.55));
    seed::forecast(s, None, |_, _| {});
    seed::forecast(s, Some(&open), |_, forecast| forecast.quality_state = RunQuality::Invalid);

    let board = build(s).unwrap();
    check(
        &board,
        json!({
            "resolved_runs": 2, "pending_runs": 1, "unlinked_runs": 1, "scored_markets": 2,
            "published_forecasts": 4, "unknown_forecasts": 1, "distinct_markets": 3,
            // (0.8-1)² = 0.04 and 0.6² = 0.36
            "avg_model_brier": 0.2,
            // 0.25 and 0.2025
            "head_to_head_market_brier": 0.2263,
            "head_to_head_markets": 2, "direction_calls": 2, "direction_hits": 1,
            "trade_count": 2, "trade_wins": 1, "total_pnl": 0.0, "roi_per_trade": 0.0,
        }),
    );
    let resolved = board["resolved"].as_array().unwrap();
    let pnl = |title: &str| &resolved.iter().find(|row| row["title"] == title).unwrap()["trade_pnl"];
    assert_eq!((pnl("Market won"), pnl("Market lost")), (&json!(100.0), &json!(-100.0)));
    let slices = &board["template_slices"];
    assert_eq!((&slices[0]["key"], &slices[0]["total_pnl"]), (&json!("legal_case"), &json!(-100.0)));
    assert_eq!((&slices[1]["key"], &slices[1]["total_pnl"]), (&json!("official_event"), &json!(100.0)));
    let counts: Vec<_> = board["buckets"].as_array().unwrap().iter().map(|b| b["count"].clone()).collect();
    assert_eq!(counts, [0, 0, 0, 1, 1]);
    assert_eq!(board["pending"][0]["title"], "Market open");
}

#[test]
fn blind_reads_of_an_earlier_version_have_their_own_average() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let market = seed::market(s, "blind", Some("yes"));
    seed::forecast(s, Some(&market), |_, forecast| forecast.blind_p_hat = Some(0.9));
    for probability in [0.5, 0.7] {
        seed::forecast(s, Some(&market), |_, forecast| {
            forecast.blind_p_hat = Some(probability);
            forecast.prompt_versions_json = json!({"blind_probability": "blind_probability_v1"});
        });
    }
    // 0.1² = 0.01, and 0.5² = 0.25. The second run of the earlier version does not count.
    check(
        &build(s).unwrap(),
        json!({
            "blind_markets": 1, "avg_blind_brier": 0.01,
            "earlier_blind_markets": 1, "avg_earlier_blind_brier": 0.25,
        }),
    );
}

#[test]
fn a_tiny_score_does_not_become_zero() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let market = seed::market(s, "tiny", Some("yes"));
    seed::forecast(s, Some(&market), |_, forecast| {
        (forecast.p_hat, forecast.market_mid_prob) = (Some(0.9994), Some(0.9995));
    });
    let board = build(s).unwrap();
    for score in [&board["resolved"][0]["model_brier"], &board["summary"]["head_to_head_market_brier"]] {
        let score = score.as_f64().unwrap();
        assert!(0.0 < score && score < 0.001, "{score}");
    }
}

fn note(s: &mut Session, run_id: i32, event_type: JournalEventType, payload: Value) {
    let mut event = JournalEvent {
        id: 0,
        analysis_run_id: run_id,
        event_type,
        payload_json: payload,
        created_at: py::now(),
    };
    event.insert(s).unwrap();
}

#[test]
fn repeats_are_counted_and_the_latest_journal_entry_is_scored() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let market = seed::market(s, "journal", Some("yes"));
    let run = seed::forecast(s, Some(&market), |_, forecast| forecast.p_hat = Some(0.7));
    seed::forecast(s, Some(&market), |_, forecast| forecast.is_repeat = true);
    note(s, run.id, JournalEventType::Before, json!({"prior_probability": 0.9}));
    note(s, run.id, JournalEventType::Before, json!({"prior_probability": 0.35}));
    note(s, run.id, JournalEventType::After, json!({"decision": "yes"}));
    check(
        &build(s).unwrap(),
        json!({
            "published_forecasts": 2, "distinct_markets": 1, "repeated_forecasts": 1,
            "user_before_markets": 1, "avg_user_before_brier": 0.4225,
            "user_after_calls": 1, "user_after_hits": 1,
        }),
    );
}

#[test]
fn another_run_on_the_same_market_does_not_count_again() {
    let db = TestDb::new();
    let s = &mut db.database.session().unwrap();
    let often = seed::market(s, "often", Some("yes"));
    let other = seed::market(s, "other", Some("no"));
    // The first run gave no number, so the second one counts.
    for probability in [None, Some(0.3), Some(0.9), Some(0.95)] {
        seed::forecast(s, Some(&often), |run, forecast| {
            (run.recommendation_label, run.yes_exec_price) = (RecommendationLabel::LeanYes, Some(0.5));
            (forecast.p_hat, forecast.market_mid_prob) = (probability, Some(0.5));
        });
    }
    seed::forecast(s, Some(&other), |_, forecast| {
        (forecast.p_hat, forecast.market_mid_prob) = (Some(0.1), Some(0.2));
    });
    let board = build(s).unwrap();
    check(
        &board,
        json!({
            "resolved_runs": 5, "resolved_markets": 2, "scored_markets": 2, "head_to_head_markets": 2,
            // (0.49 + 0.01) / 2 and (0.25 + 0.04) / 2
            "head_to_head_model_brier": 0.25, "head_to_head_market_brier": 0.145,
            "direction_calls": 2, "direction_hits": 1, "trade_count": 1, "total_pnl": 100.0,
        }),
    );
    let counts: Vec<_> = board["buckets"].as_array().unwrap().iter().map(|b| b["count"].clone()).collect();
    assert_eq!(counts, [1, 1, 0, 0, 0]);
    assert_eq!(board["template_slices"][0]["markets"], 2);
    assert_eq!(board["resolved"].as_array().unwrap().len(), 5);
}
