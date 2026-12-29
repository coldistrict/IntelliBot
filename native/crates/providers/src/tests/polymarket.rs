use chrono::{DateTime, TimeDelta, Timelike, Utc};
use ib_core::matching;
use ib_core::ports::{MarketRecord, MarketSource};
use ib_core::py;
use serde_json::{Value, json};

use super::server::Server;
use crate::polymarket::{Page, Polymarket};

/// A market as the feed describes it, with some fields replaced.
pub fn market(changes: Value) -> Value {
    let mut market = json!({
        "id": "fed-cut",
        "question": "Will the Fed cut rates?",
        "outcomes": "[\"Yes\", \"No\"]",
        "outcomePrices": "[\"0.41\", \"0.59\"]",
        "bestBid": "0.40",
        "bestAsk": "0.42",
        "endDate": "2038-06-30T17:30:00Z",
        "endDateIso": "2038-06-30",
        "active": "true",
        "closed": "false",
        "slug": "fed-cut",
        "events": [{"slug": "fed-decision", "title": "Fed decision", "featured": true}],
    });
    market.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
    market
}

fn feed(answers: Vec<Value>) -> (Server, Polymarket) {
    let server = Server::in_turn(answers.into_iter().map(|answer| (200, answer)).collect());
    let feed = Polymarket::new(&server.settings(&[]), true);
    (server, feed)
}

/// What the feed's answer for one market becomes.
fn read(changes: Value) -> MarketRecord {
    feed(vec![market(changes)]).1.by_id("fed-cut").unwrap().unwrap()
}

fn ids(page: &Page) -> Vec<&str> {
    page.items.iter().map(|record| record.polymarket_id.as_str()).collect()
}

#[test]
fn a_market_is_read_with_its_event_and_exact_expiry() {
    let (server, feed) = feed(vec![json!({"markets": [market(json!({}))]})]);
    let page = feed.discover(None, "popular", 10, None).unwrap();
    let asked = &server.asked()[0];
    assert_eq!(asked.path, "/markets/keyset");
    assert_eq!((asked.query["order"].as_str(), asked.query["closed"].as_str()), ("volumeNum", "false"));
    assert!(!asked.query.contains_key("after_cursor"));
    assert_eq!(page.next_cursor, None);
    let record = &page.items[0];
    assert_eq!(record.url.as_deref(), Some("https://polymarket.com/event/fed-decision/fed-cut"));
    assert_eq!((record.yes_bid, record.yes_ask, record.spread), (Some(0.4), Some(0.42), Some(0.02)));
    assert_eq!(record.event_title.as_deref(), Some("Fed decision"));
    assert!(record.featured);
    assert_eq!(record.expiry_at.unwrap().hour(), 17);
}

#[test]
fn a_search_lists_each_market_of_an_event_once() {
    let bitcoin = json!({
        "id": "bitcoin-100k", "question": "Will Bitcoin hit $100k?", "outcomes": ["Yes", "No"], "active": true,
    });
    let event = json!({
        "slug": "bitcoin-markets", "title": "Bitcoin markets", "category": "Crypto", "new": true,
        "markets": [bitcoin],
    });
    let (server, live) =
        feed(vec![json!({"events": [event]}), json!({"markets": [bitcoin], "events": [event]})]);
    let page = live.discover(Some(" bitcoin & more "), "popular", 5, None).unwrap();
    let asked = &server.asked()[0];
    assert_eq!(asked.path, "/public-search");
    assert_eq!(asked.query["q"], "bitcoin & more");
    assert_eq!(
        (asked.query["limit_per_type"].as_str(), asked.query["events_status"].as_str()),
        ("5", "active")
    );
    assert_eq!((page.items[0].category.as_deref(), page.items[0].is_new), (Some("Crypto"), true));
    assert_eq!(ids(&live.discover(Some("bitcoin"), "popular", 5, None).unwrap()), ["bitcoin-100k"]);
}

#[test]
fn discovery_skips_unusable_markets_and_resumes_inside_a_batch() {
    let (server, feed) = feed(vec![json!({
        "markets": [
            market(json!({"id": "team", "outcomes": ["Team A", "Team B"]})),
            market(json!({"id": "done", "closed": true})),
            market(json!({"id": "inactive", "active": false})),
            market(json!({"id": "expired", "endDate": "2020-01-01T12:00:00Z"})),
            market(json!({"id": "current"})),
            market(json!({"id": "next"})),
        ],
        "next_cursor": "gamma-2",
    })]);
    let first = feed.discover(None, "trending", 1, Some("0.gamma-1")).unwrap();
    assert_eq!(ids(&first), ["current"]);
    // The batch still has a row, so the same Gamma cursor is loaded again.
    assert_eq!(first.next_cursor.as_deref(), Some("5.gamma-1"));
    let second = feed.discover(None, "trending", 1, first.next_cursor.as_deref()).unwrap();
    assert_eq!(ids(&second), ["next"]);
    assert_eq!(second.next_cursor.as_deref(), Some("0.gamma-2"));
    for asked in server.asked() {
        assert_eq!(
            (asked.query["order"].as_str(), asked.query["after_cursor"].as_str()),
            ("volume24hr", "gamma-1")
        );
    }
}

#[test]
fn missing_or_crossed_quotes_stay_empty() {
    let record = read(json!({"bestAsk": null}));
    assert_eq!((record.yes_ask, record.no_bid, record.no_ask), (None, None, Some(0.6)));
    let record = read(json!({"bestAsk": 0.38}));
    assert_eq!((record.yes_bid, record.no_ask), (None, None));
}

#[test]
fn quotes_of_a_reversed_market_are_turned_to_the_yes_side() {
    let record = read(json!({
        "version": "v2", "outcomes": ["No", "Yes"], "positionIds": ["18", "19"], "oneDayPriceChange": 0.1,
    }));
    assert_eq!(record.yes_token_id.as_deref(), Some("19"));
    assert_eq!((record.yes_bid, record.yes_ask, record.change_24h), (Some(0.58), Some(0.6), Some(-0.1)));
}

#[test]
fn only_exact_settlement_prices_resolve_a_closed_market() {
    for (prices, expected) in [
        (json!([0, 1]), Some("no")),
        (json!([1, 0]), Some("yes")),
        (json!([1, 1]), None),
        (json!([0, 0]), None),
        (json!([0.99, 0.01]), None),
    ] {
        let closed = "2026-06-01 12:30:00+00";
        let record = read(json!({"closed": true, "outcomePrices": prices, "closedTime": closed}));
        assert_eq!(record.resolved_outcome.as_deref(), expected);
        assert_eq!(record.closed_time, py::parse_time("2026-06-01T12:30:00Z"));
    }
    let disputed = json!({"closed": true, "outcomePrices": [1, 0], "umaResolutionStatus": "disputed"});
    assert_eq!(read(disputed).resolved_outcome, None);
    assert_eq!(feed(vec![market(json!({}))]).1.by_id("different-id").unwrap(), None);
}

#[test]
fn an_outage_is_not_an_empty_result() {
    let down = Server::new(|_| (404, json!({})));
    let feed = Polymarket::new(&down.settings(&[]), true);
    assert_eq!(feed.discover(None, "popular", 25, None).unwrap_err().class(), "MarketFeedUnavailable");
    assert_eq!(
        feed.discover(Some("test"), "popular", 25, None).unwrap_err().class(),
        "MarketFeedUnavailable"
    );
    assert_eq!(feed.price_history("1", "1w").unwrap_err().class(), "MarketFeedUnavailable");
    assert_eq!(feed.search("test", 8).unwrap(), []);
    let empty = Server::new(|_| (200, json!({"markets": []})));
    let feed = Polymarket::new(&empty.settings(&[]), true);
    assert!(feed.discover(None, "popular", 25, None).unwrap().items.is_empty());

    let off = Polymarket::new(&empty.settings(&[]), false);
    assert!(off.discover(None, "popular", 25, None).unwrap().items.is_empty());
    assert_eq!((off.by_id("1").unwrap(), off.by_url("https://x.com/a").unwrap()), (None, None));
    assert_eq!(empty.asked().len(), 1);
}

#[test]
fn prices_are_sorted_checked_and_deduplicated() {
    let (server, feed) = feed(vec![json!({"data": [
        {"timestamp": 120, "price": 0.6},
        {"timestamp": 60, "price": 0.4},
        {"timestamp": 60, "price": 0.5},
        {"timestamp": 200, "price": "NaN"},
        {"timestamp": 190, "price": 1.2},
        {"timestamp": 1e100, "price": 0.5},
    ]})]);
    let points = feed.price_history("123", "1w").unwrap();
    assert_eq!(points.iter().map(|point| point.price).collect::<Vec<_>>(), [0.5, 0.6]);
    let query = &server.asked()[0].query;
    let asked = ["token_id", "interval", "bucket_seconds"].map(|name| query[name].as_str());
    assert_eq!(asked, ["123", "1w", "3600"]);
}

#[test]
fn only_a_passing_failure_is_tried_again() {
    for (status, requests) in [(502, 2), (503, 2), (504, 2), (404, 1), (429, 1)] {
        let server = Server::in_turn(vec![(status, json!({})), (200, market(json!({})))]);
        let found = Polymarket::new(&server.settings(&[]), true).by_id("fed-cut").unwrap();
        assert_eq!((found.is_some(), server.asked().len()), (requests == 2, requests), "{status}");
    }
}

#[test]
fn a_partial_page_keeps_the_place_of_the_batch_that_failed() {
    // The feed counts from 1: Python reads an id of 0 as missing. 40 open markets in the first batch, the others closed.
    let first: Vec<_> = (1..=100).map(|n| market(json!({"id": n, "closed": n > 40}))).collect();
    let answers = vec![(200, json!({"markets": first, "next_cursor": "gamma-2"})), (404, json!({}))];
    let server = Server::in_turn(answers);
    let page = Polymarket::new(&server.settings(&[]), true).discover(None, "popular", 70, None).unwrap();
    assert_eq!((page.items.len(), page.next_cursor.as_deref()), (40, Some("0.gamma-2")));
}

#[test]
fn discovery_looks_further_while_the_page_is_empty_but_not_forever() {
    let teams = json!([market(json!({"id": "team", "outcomes": ["Up", "Down"]}))]);
    let mut batches: Vec<_> =
        (1..7).map(|n| json!({"markets": teams, "next_cursor": format!("gamma-{n}")})).collect();
    batches[4]["markets"] = json!([market(json!({"id": "found"}))]);
    let page = feed(batches).1.discover(None, "newest", 70, None).unwrap();
    assert_eq!((ids(&page), page.next_cursor.as_deref()), (vec!["found"], Some("0.gamma-5")));

    let (server, live) = feed(vec![json!({"markets": teams, "next_cursor": "more"})]);
    let page = live.discover(None, "newest", 70, None).unwrap();
    assert_eq!((page.items.len(), page.next_cursor.as_deref()), (0, Some("0.more")));
    assert_eq!(server.asked().len(), 6);
}

#[test]
fn closing_soon_starts_two_days_out() {
    let (server, feed) = feed(vec![json!({"markets": []})]);
    for (view, hours) in [("closing_soon", 48), ("trending", 0)] {
        feed.discover(None, view, 25, None).unwrap();
        let start: DateTime<Utc> =
            py::parse_time(&server.asked().last().unwrap().query["end_date_min"]).unwrap();
        assert!((start - Utc::now() - TimeDelta::hours(hours)).abs() < TimeDelta::minutes(1));
    }
}

#[test]
fn an_address_finds_its_market_or_the_only_market_of_its_event() {
    let several = |count: usize| {
        let markets: Vec<_> = (1..=count).map(|n| market(json!({"id": n}))).collect();
        Server::new(move |asked| match asked.path.as_str() {
            "/events/slug/a%20b" => (200, json!({"slug": "a b", "markets": markets})),
            _ => (404, json!({})),
        })
    };
    let read = |count| {
        let server = several(count);
        Polymarket::new(&server.settings(&[]), true).by_url("https://polymarket.com/event/a b/?tid=1#x")
    };
    assert_eq!(read(1).unwrap().unwrap().polymarket_id, "1");
    assert_eq!(read(0).unwrap(), None);
    assert_eq!(read(2).unwrap_err().class(), "MarketSelectionError");
}

#[test]
fn near_ties_and_other_dates_or_thresholds_do_not_link_by_themselves() {
    let named = |id: &str, title: &str| MarketRecord {
        polymarket_id: id.into(),
        title: title.into(),
        status: Some("active".into()),
        ..MarketRecord::default()
    };
    let june = named("1", "Will the Fed cut by June 2027?");
    let same = named("2", "Will the Fed cut by June 2027?");
    assert!(!matching::rank(&june.title, vec![june.clone(), same])[0].0.auto_link);
    let july = named("2", "Will the Fed cut by July 2027?");
    let (found, record) = matching::rank(&june.title, vec![july, june.clone()]).remove(0);
    assert_eq!((found.auto_link, record.polymarket_id.as_str()), (true, "1"));
    for claim in ["Will the Fed cut by July 2027?", "Will the Fed cut by 25 bps by June 2027?"] {
        assert!(!matching::assess(claim, &june).auto_link, "{claim}");
    }
    let raise = named("3", "Will the Fed increase interest rates by 25 bps in January 2027?");
    assert!(!matching::assess(&raise.title.replace("increase", "decrease"), &raise).auto_link);
}

/// One event with a market for each price, as the feed lists them.
fn bitcoin_prices() -> Value {
    let price = |(id, title): (usize, &str)| market(json!({"id": id, "question": title}));
    let titles = [
        "Will Bitcoin reach $100,000 in December?",
        "Will Bitcoin reach $82,500 in December?",
        "Will Bitcoin reach $47,500 in December?",
        "Will Bitcoin dip to $50,000 in December?",
        "Will Bitcoin dip to $47,500 in December?",
    ];
    let markets: Vec<_> = (1..).zip(titles).map(price).collect();
    json!({"events": [{"slug": "btc", "title": "What price will Bitcoin hit in December?", "markets": markets}]})
}

fn searched(answer: &Value, query: &str, limit: usize) -> Vec<String> {
    let page = feed(vec![answer.clone()]).1.discover(Some(query), "trending", limit, None).unwrap();
    page.items.into_iter().map(|record| record.polymarket_id).collect()
}

#[test]
fn a_search_shows_the_market_with_all_its_words_and_numbers_first() {
    let found = |query: &str, limit| searched(&bitcoin_prices(), query, limit);
    assert_eq!(found("Bitcoin dip to $47,500 in December", 70), ["5", "3", "4", "1", "2"]);
    assert_eq!(found("bitcoin 47.5k", 70), ["3", "5", "1", "2", "4"]);
    // The best one is not cut off, and a search that fits all of them equally keeps their order.
    assert_eq!(found("Bitcoin dip to $47,500 in December", 1), ["5"]);
    assert_eq!(found("bitcoin december", 70), ["1", "2", "3", "4", "5"]);
}

#[test]
fn a_search_by_topic_keeps_the_order_of_the_events() {
    let event = |slug: &str, titles: [&str; 2]| {
        let markets = titles.map(|title| market(json!({"id": title, "question": title})));
        json!({"slug": slug, "title": slug, "markets": markets})
    };
    let winner = ["Will the Jets win the NFL championship?", "Will the Bears win the NFL championship?"];
    let shower = ["Will the shower at the Super Bowl be blue?", "Will the shower at the Super Bowl be red?"];
    let answer = json!({"events": [event("winner", winner), event("shower", shower)]});
    assert_eq!(searched(&answer, "super bowl 2027", 70), [winner, shower].concat());
    assert_eq!(searched(&answer, "bears", 70), [winner[1], winner[0], shower[0], shower[1]]);
}

#[test]
fn a_claim_is_also_searched_by_its_main_words_and_keeps_its_best_markets() {
    let server = Server::new(|asked| {
        let is_short = asked.query["q"] == "bitcoin decrease 47500 december";
        (200, if is_short { bitcoin_prices() } else { json!({"events": []}) })
    });
    let feed = Polymarket::new(&server.settings(&[]), true);
    let found = feed.search("Will Bitcoin fall to $47,500 in December?", 1).unwrap();
    assert_eq!(found.iter().map(|record| record.polymarket_id.as_str()).collect::<Vec<_>>(), ["5"]);
    let mut asked: Vec<_> = server.asked().iter().map(|asked| asked.query["q"].clone()).collect();
    asked.sort();
    assert_eq!(asked, ["Will Bitcoin fall to $47,500 in December?", "bitcoin decrease 47500 december"]);
}
