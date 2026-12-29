//! When a typed question links to a market by itself. A wrong link would compare the forecast
//! with the wrong price and score it against the wrong outcome.

use ib_core::ports::MarketRecord;
use ib_core::{matching, py, testing};

fn market(title: &str, end: &str) -> MarketRecord {
    MarketRecord {
        polymarket_id: title.into(),
        title: title.into(),
        status: Some("active".into()),
        expiry_at: py::parse_time(end),
        ..MarketRecord::default()
    }
}

fn links(claim: &str, title: &str, end: &str) -> bool {
    matching::assess(claim, &market(title, end)).auto_link
}

const FED: &str = "Will the Fed increase interest rates by 25 bps after the January 2027 meeting?";
const DIP: &str = "Will Bitcoin dip to $47,500 in December?";
const ABOVE: &str = "Will the price of Bitcoin be above $60,000 on December 31?";
const NOMINEE: &str = "Will Donald Trump win the 2028 Republican presidential nomination?";
const INVADE: &str = "Will China invade Taiwan by December 31, 2027?";
const STRIKE: &str = "Will Israel strike Iran by June 30, 2027?";
const CUTS: &str = "Will 4 or more Fed rate cuts happen in 2027?";
const OUT: &str = "Pete Hegseth out as Secretary of Defense by June 30, 2027?";
const SPAIN: &str = "Will Pedro Sánchez be the next Prime Minister of Spain?";
const MODEL: &str = "Will Google have the best AI model at the end of January 2027?";
const INFLATION: &str = "Will UK annual inflation be 3.1% or less in December?";
const TWEETS: &str = "Will Elon Musk post 160-179 tweets from December 25 to January 1, 2027?";
const FUNDS: &str = "Will the target federal funds rate be ≥4.5% at the end of 2027?";

/// The time in the feed is the end of the day in New York.
const NEW_YEAR: &str = "2027-01-01T05:00:00Z";
const LATER: &str = "2027-12-31T23:59:00Z";

#[test]
fn the_same_question_in_other_words_links() {
    testing::stop_clock(py::parse_time("2026-12-29T12:00:00Z").unwrap());
    for (claim, title, end) in [
        ("Will the Fed raise interest rates by 25 basis points at its January 2027 meeting?", FED, LATER),
        ("will the federal reserve hike rates 25bps at the january meeting", FED, LATER),
        ("Will the U.S. Fed increase rates by 25 bps after its Jan 2027 meeting?", FED, LATER),
        ("Will Bitcoin fall to $47.5k in December?", DIP, NEW_YEAR),
        ("Will BTC drop to 47500 in December 2026?", DIP, NEW_YEAR),
        ("In December, will Bitcoin dip to $47,500?", DIP, NEW_YEAR),
        ("Will Bitcoin be over $60k on 31 December 2026?", ABOVE, NEW_YEAR),
        ("Will Bitcoin be higher than $60,000 on Dec. 31st?", ABOVE, NEW_YEAR),
        ("Will Donald Trump win the Republican presidential nomination in 2028?", NOMINEE, LATER),
        ("Will China invade Taiwan by the end of 2027?", INVADE, LATER),
        ("Will China invade Taiwan before 2028?", INVADE, LATER),
        ("Will Bitcoin hit $100,000 before July 2027?", "Will Bitcoin hit $100k by June 30, 2027?", LATER),
        // The figure for December comes in January.
        ("Will UK annual inflation be at most 3.1% in December?", INFLATION, "2027-01-20T12:00:00Z"),
        (TWEETS, TWEETS, NEW_YEAR),
        ("Will at least four Fed rate cuts happen in 2027?", CUTS, LATER),
        ("Will Pete Hegseth be out as Secretary of Defense by June 30?", OUT, "2027-06-30T23:59:00Z"),
        ("Will Pedro Sanchez be the next prime minister of Spain?", SPAIN, LATER),
        ("Will Google have the best AI model at the end of January?", MODEL, LATER),
        ("Will the target federal funds rate be 4.50% or higher at the end of 2027?", FUNDS, LATER),
        ("Will the target federal funds rate be at least 4.5 percent at the end of 2027?", FUNDS, LATER),
    ] {
        assert!(links(claim, title, end), "{claim}");
        assert!(links(title, title, end), "{title}");
    }
}

#[test]
fn a_similar_question_never_links() {
    testing::stop_clock(py::parse_time("2026-12-29T12:00:00Z").unwrap());
    for (claim, title, end) in [
        // The other direction.
        ("Will the Fed cut interest rates by 25 basis points at its January 2027 meeting?", FED, LATER),
        ("Will Bitcoin reach $47,500 in December?", DIP, NEW_YEAR),
        ("Will Bitcoin be below $60,000 on December 31?", ABOVE, NEW_YEAR),
        ("Will Donald Trump lose the 2028 Republican presidential nomination?", NOMINEE, LATER),
        ("Will Donald Trump not win the 2028 Republican presidential nomination?", NOMINEE, LATER),
        ("Will 4 or more Fed rate hikes happen in 2027?", CUTS, LATER),
        // A price can hit a number from both sides.
        ("Will Bitcoin hit $47,500 in December?", DIP, NEW_YEAR),
        // Another number.
        ("Will the Fed raise interest rates by 50 basis points at its January 2027 meeting?", FED, LATER),
        ("Will the Fed raise interest rates by 25+ bps at its January 2027 meeting?", FED, LATER),
        ("Will the Fed raise interest rates at its January 2027 meeting?", FED, LATER),
        ("Will Bitcoin dip to $45,000 in December?", DIP, NEW_YEAR),
        ("Will Bitcoin dip to $47.5 in December?", DIP, NEW_YEAR),
        ("Will exactly 4 Fed rate cuts happen in 2027?", CUTS, LATER),
        ("Will 4 Fed rate cuts happen in 2027?", CUTS, LATER),
        ("Will 4 or fewer Fed rate cuts happen in 2027?", CUTS, LATER),
        ("Will the target federal funds rate be 4.5% at the end of 2027?", FUNDS, LATER),
        ("Will the target federal funds rate be ≤4.5% at the end of 2027?", FUNDS, LATER),
        // Another date.
        ("Will the Fed raise interest rates by 25 basis points at its March 2027 meeting?", FED, LATER),
        ("Will the Fed raise interest rates by 25 basis points at its January 2028 meeting?", FED, LATER),
        ("Will Bitcoin dip to $47,500 in January?", DIP, NEW_YEAR),
        ("Will Bitcoin dip to $47,500 in December 2027?", DIP, NEW_YEAR),
        ("Will Bitcoin dip to $47,500 by December 31?", DIP, NEW_YEAR),
        ("Will Bitcoin dip to $47,500 on December 31?", DIP, NEW_YEAR),
        ("Will Bitcoin be above $60,000 on December 30?", ABOVE, NEW_YEAR),
        ("Will China invade Taiwan by June 30, 2027?", INVADE, LATER),
        ("Will China invade Taiwan by the end of 2026?", INVADE, LATER),
        ("Will China invade Taiwan in 2027?", INVADE, LATER),
        ("Will China invade Taiwan before 2027?", INVADE, LATER),
        ("Will China invade Taiwan after December 31, 2027?", INVADE, LATER),
        ("Will China invade Taiwan?", INVADE, LATER),
        ("Will Google have the best AI model by the end of January 2027?", MODEL, LATER),
        // Another person or thing.
        ("Will Donald Trump Jr. win the 2028 Republican presidential nomination?", NOMINEE, LATER),
        ("Will Trump win the 2028 Republican presidential nomination?", NOMINEE, LATER),
        ("Will J.D. Vance win the 2028 Republican presidential nomination?", NOMINEE, LATER),
        ("Will Donald Trump win the 2028 Democratic presidential nomination?", NOMINEE, LATER),
        ("Will Google have the best Math AI model at the end of January 2027?", MODEL, LATER),
        ("Will Google have the second-best AI model at the end of January 2027?", MODEL, LATER),
        ("Will Ethereum dip to $47,500 in December?", DIP, NEW_YEAR),
        // The same words in another order.
        ("Will Iran strike Israel by June 30, 2027?", STRIKE, LATER),
    ] {
        assert!(!links(claim, title, end), "{claim}\n{title}");
        assert!(!links(title, claim, end), "{title}\n{claim}");
    }
}

#[test]
fn the_right_market_comes_first_and_clearly_ahead() {
    testing::stop_clock(py::parse_time("2026-12-29T12:00:00Z").unwrap());
    let listed = |titles: &[&str]| titles.iter().map(|title| market(title, LATER)).collect::<Vec<_>>();
    let ranked = matching::rank(
        "Will the Fed raise interest rates by 25 basis points at its January 2027 meeting?",
        listed(&[
            "Will the Fed decrease interest rates by 50+ bps after the January 2027 meeting?",
            "Will the Fed decrease interest rates by 25 bps after the January 2027 meeting?",
            "Will there be no change in Fed interest rates after the January 2027 meeting?",
            FED,
            "Will the Fed increase interest rates by 50+ bps after the January 2027 meeting?",
            "Will the Fed increase interest rates by 25 bps after the March 2027 meeting?",
        ]),
    );
    assert_eq!((ranked[0].1.title.as_str(), ranked[0].0.auto_link), (FED, true));
    for (other, record) in &ranked[1..] {
        assert!(other.score < ranked[0].0.score - 0.3 && other.confidence == "low", "{}", record.title);
    }

    // Without a first name it can be anyone of the family, but no one else.
    let ranked = matching::rank(
        "Will Trump win the 2028 Republican presidential nomination?",
        listed(&[
            "Will J.D. Vance win the 2028 Republican presidential nomination?",
            "Will Donald Trump Jr. win the 2028 Republican presidential nomination?",
            NOMINEE,
        ]),
    );
    let found: Vec<_> = ranked.iter().map(|(found, _)| (found.confidence, found.auto_link)).collect();
    assert_eq!(found, [("medium", false), ("medium", false), ("low", false)]);
    assert_eq!(ranked[0].1.title, NOMINEE);
}
