//! What is searched on the web, which pages are left out and which ones get a place.

use chrono::{DateTime, TimeDelta, Utc};

use super::*;
use crate::questions::news_subject;
use crate::search::{Searched, repeats_market, search, search_relevance, search_requests};
use crate::topic::Topic;

const CEASEFIRE: &str = "US x Iran effective ceasefire continues through January 8, 2027?";
const CUBA: &str = "US x Cuba effective ceasefire continues through January 15, 2027?";
const INVASION: &str = "Will the U.S. invade Cuba in 2026?";
const FED: &str = "Will the Fed increase interest rates by 25 bps after the January 2027 meeting?";
const BITCOIN: &str = "Will Bitcoin dip to $47,500 in December?";
const OPENAI: &str = "Will OpenAI have the best AI model at the end of December 2026?";
const FRANCE: &str = "Will David Lisnard win the 2027 French presidential election?";
const CITY: &str = "Will Manchester City FC win on 2026-12-29?";
const CHESS: &str = "Will Magnus Carlsen win the 2026 FIDE World Blitz Open Championship?";
const UFO: &str = "Trump declassifies new UFO files by January 8, 2027?";
const HOUSE: &str = "Will the republicans win the house in the 2026 midterms?";
const LAWSUIT: &str = "Will Anthropic win its lawsuit against the dod?";

/// Pages about a market, with the addresses and titles that real searches found or in their style.
const COPIES: &[(&str, &str, &str)] = &[
    (
        CEASEFIRE,
        "wyldmarkets.com/a",
        "US x Iran effective ceasefire continues through January 8, 2027? — 47% YES",
    ),
    (CEASEFIRE, "predictioncircle.com/a", "US x Iran Effective Ceasefire Continues Through January 8, 2027"),
    (CEASEFIRE, "alphio.ai/a", "US-Iran effective ceasefire continues through...?"),
    (
        CEASEFIRE,
        "probly.com/a",
        "US-Iran effective ceasefire continues through...? | PROBLY Prediction Market",
    ),
    (
        CEASEFIRE,
        "brierpoint.com/a",
        "US x Iran effective ceasefire continues through January 8, 2027?: price and rules",
    ),
    (
        CEASEFIRE,
        "agenticlearning.ai/a",
        "US x Iran effective ceasefire continues through January 31, 2027? | Agent",
    ),
    (CEASEFIRE, "cleus.ai/a", "US-Iran effective ceasefire continues through... | Cleus"),
    (CEASEFIRE, "betmoar.fun/a", "Us X Iran Effective Ceasefire Continues Through January 8 2027 20261130"),
    (
        CEASEFIRE,
        "coinstats.app/world/us-iran-effective-ceasefire-continues-throughptptpt-20261130/",
        "Politics",
    ),
    (CEASEFIRE, "cryptoslate.com/predictions/market/us-iran-truce/", "Politics Iran"),
    (CEASEFIRE, "a.com/a", "Will US x Iran have an effective ceasefire by August 31, 2026?"),
    (CEASEFIRE, "a.com/a", "Will the US and Iran sign a deal by August 31?"),
    (CEASEFIRE, "a.com/a", "US announces new Iran agreement by…?"),
    (CEASEFIRE, "a.com/a", "US-Iran nuclear deal by…: December 31 leads at 8%"),
    (CEASEFIRE, "a.com/a", "Iran ceasefire odds fall 20 points to 78 percent"),
    (CEASEFIRE, "a.com/a", "Bettors on Polymarket see a strong chance of an Iran deal"),
    (CUBA, "a.com/a", "US x Cuba effective ceasefire continues through Jan 31"),
    // The same series for another country.
    (CUBA, "a.com/a", "US x Iran effective ceasefire continues through January 8, 2027?"),
    (INVASION, "www.lines.com/a", "Will the U.S. Invade Cuba in 2026? Odds | Lines.com"),
    (INVASION, "futuresearch.ai/a", "Will the U.S. invade Cuba in 2026? — FutureSearch"),
    (INVASION, "a.com/event/will-the-us-invade-cuba-in-2026", "Cuba | Markets"),
    (FED, "a.com/a", "Will the Fed increase interest rates by 25 bps after the March 2027 meeting?"),
    (FED, "a.com/a", "Fed interest rate odds: January hike chances surge"),
    (BITCOIN, "a.com/a", "Will Bitcoin dip to $47,500 in December? | Live chances"),
    (BITCOIN, "a.com/a", "Will Bitcoin dip to $45,000 in December?"),
    (OPENAI, "a.com/a", "Will OpenAI have the best AI model at the end of January 2027?"),
    (OPENAI, "a.com/a", "Which company has the best AI model end of December?"),
    (FRANCE, "a.com/a", "Will David Lisnard win the 2027 French presidential election? 9% chance"),
    (CITY, "a.com/a", "Will Manchester City FC win on 2027-01-02?"),
    (CITY, "a.com/a", "Everton vs Manchester City: betting tips and best prices"),
    (CHESS, "a.com/a", "Will Magnus Carlsen win the 2026 FIDE World Blitz Championship? - Forecast"),
    (UFO, "a.com/a", "Trump declassifies new UFO files by...?"),
    (UFO, "a.com/a", "Trump declassifies new UFO files by December 31"),
];

/// Reports in the style of those that a public search finds for the same questions.
const REPORTS: &[(&str, &str)] = &[
    (CEASEFIRE, "Iran and US agree to halt attacks and renew talks, official says"),
    (CEASEFIRE, "US-Iran war: Will peace talks resume, and when?"),
    (CEASEFIRE, "Qatar says efforts to revive US-Iran talks continue despite long break"),
    (CEASEFIRE, "US-Iran ceasefire holds for a third day"),
    (CEASEFIRE, "Iran must open the strait by January 5: US envoy"),
    (CUBA, "Cuba confirms talks with US officials, wants end to energy blockade"),
    (CUBA, "Cuba on edge as rumours of US military action rattle island"),
    (INVASION, "Is the U.S. Planning to Invade Cuba?"),
    (INVASION, "Cuba warns against US invasion: Will Trump topple its government?"),
    (INVASION, "As the US threatens Cuba, what are the possible scenarios?"),
    (INVASION, "US will invade Cuba in 2026, senator warns"),
    (INVASION, "US could invade Cuba in 2026, report says"),
    (FED, "Will the Fed Raise Interest Rates Again in January 2027?"),
    (FED, "Fed raises rates, signals more hikes in 2027 to fight inflation"),
    (BITCOIN, "Bitcoin crashes below $48,000 for the first time since February"),
    (BITCOIN, "Bitcoin price today: BTC slips to $47,000 before the December options expiry"),
    (OPENAI, "Is OpenAI falling behind in the AI race?"),
    (OPENAI, "OpenAI model takes first place on the coding leaderboard"),
    (FRANCE, "David Lisnard would beat Marine Le Pen in 2027 second round, poll suggests"),
    (CITY, "Man City beat Newcastle despite goalkeeper's mistake"),
    (CITY, "Manchester City team news before the trip to Everton on December 29"),
    (CHESS, "Magnus Carlsen wins World Blitz Championship"),
    (CHESS, "Magnus Carlsen wins 2026 FIDE World Blitz Championship"),
    (UFO, "Trump declassifies new UFO files"),
    (UFO, "Pentagon publishes ninth release of UFO files"),
    (UFO, "What's in the Pentagon's new batch of UFO files"),
];

fn page(address: &str, title: &str) -> SearchSource {
    let url = format!("https://{address}");
    let page = result(&url, title, title, SourceTier::ReputableNews);
    SearchSource { domain: domain(Some(&url)), published_at: None, ..page }
}

/// The web as Tavily shows it: other pages for the news than for a search of everything.
#[derive(Default)]
struct Web {
    news: Vec<SearchSource>,
    all: Vec<SearchSource>,
}

impl SearchClient for Web {
    fn search(&self, _: &str, limit: usize, domains: &[String], topic: &str) -> Result<Vec<SearchSource>> {
        let pages = if topic == "news" && domains.is_empty() { &self.news } else { &self.all };
        Ok(pages.iter().take(limit).cloned().collect())
    }
}

/// The pages that get a place without reading any, and the searches.
fn find(
    client: &dyn SearchClient,
    topic: &Topic,
    asked: &str,
    with_premium: bool,
) -> (Vec<SearchSource>, Vec<Searched>) {
    let (kept, searches) = search(client, None, topic, asked, with_premium).unwrap();
    (kept.into_iter().map(|(page, _)| page).collect(), searches)
}

/// The titles that get a place.
fn kept(web: &Web, question: &str) -> Vec<String> {
    let rules = rules(question, ClaimFamily::GenericManual);
    let (found, _) = find(web, &Topic::new(&rules), question, false);
    found.into_iter().filter_map(|page| page.title).collect()
}

#[test]
fn every_question_asks_for_news_and_never_in_the_words_of_the_market() {
    let searches = |question, family, sites| {
        let rules = RuleParse { official_domains: sites, ..rules(question, family) };
        let mut topic = Topic::new(&rules);
        topic.query = "plain words".into();
        search_requests(&topic).into_iter().map(|r| (r.query, r.domains, r.topic)).collect::<Vec<_>>()
    };
    let any = Vec::<String>::new;
    let plain = |sites, topic| ("plain words".to_string(), sites, topic);
    assert_eq!(
        searches(CEASEFIRE, ClaimFamily::GenericManual, json!([])),
        [plain(any(), "news"), plain(any(), "general")]
    );
    // Official sites have a search of their own, and are not the only ones.
    let fed = vec!["federalreserve.gov".to_string()];
    assert_eq!(
        searches(FED, ClaimFamily::MacroPolicy, json!(fed)),
        [plain(any(), "news"), plain(fed, "news"), plain(any(), "general")]
    );
    let sec = vec!["sec.gov".to_string()];
    assert_eq!(
        searches("Will Apple announce a foldable iPhone?", ClaimFamily::OfficialEvent, json!(sec)),
        [plain(any(), "news"), plain(sec, "general"), plain(any(), "general")]
    );
    // Only questions about US politics ask for the forecasters who write about it.
    let polls = |question| searches(question, ClaimFamily::NarrativeManual, json!([])).swap_remove(1).0;
    assert!(polls(HOUSE).ends_with("Cook Political Report Inside Elections Sabato"));
    assert_eq!(polls(FRANCE), "plain words forecast polls election");

    let courts = vec!["uscourts.gov".to_string()];
    let lawsuit = searches(LAWSUIT, ClaimFamily::LegalCase, json!(courts));
    assert_eq!((lawsuit.len(), lawsuit[0].2, &lawsuit[1].1, &lawsuit[2].1), (3, "news", &any(), &courts));
    assert!(lawsuit[1].0.to_lowercase().contains("department of defense"));
    assert!(lawsuit[1].0.contains("injunction"));
}

#[test]
fn a_search_without_a_model_leaves_out_the_deadline() {
    for (question, subject) in [
        (CEASEFIRE, "US Iran effective ceasefire continues"),
        (INVASION, "the U.S. invade Cuba"),
        (BITCOIN, "Bitcoin dip to $47,500"),
        (OPENAI, "OpenAI have the best AI model"),
        (FRANCE, "David Lisnard win the 2027 French presidential election"),
        (CITY, "Manchester City FC win"),
        (UFO, "Trump declassifies new UFO files"),
        ("Will Messi play in the 2026 World Cup?", "Messi play in the 2026 World Cup"),
        ("Will Iran strike Israel before the end of March, 2027?", "Iran strike Israel"),
        ("Will Theresa May return?", "Theresa May return"),
    ] {
        assert_eq!(news_subject(question), subject);
    }
}

#[test]
fn a_page_that_asks_the_same_question_is_a_copy() {
    for (asked, address, title) in COPIES {
        assert!(repeats_market(asked, &page(address, title)), "{address} {title}");
    }
    for (asked, title) in REPORTS {
        assert!(!repeats_market(asked, &page("news.org/a", title)), "{title}");
    }
    // Some copies are known only by the rules of the market.
    let rules = "This market will resolve to \"Yes\" if no qualifying strike happens.";
    let with_text = |text: &str| SearchSource { excerpt: text.into(), ..page("a.com/a", "Iran") };
    assert!(repeats_market(CEASEFIRE, &with_text(rules)));
    assert!(!repeats_market(
        CEASEFIRE,
        &with_text("Traders on Polymarket put the odds of it lasting at 47%.")
    ));
    // A question about betting or a market is another matter.
    for asked in ["Will Texas legalize sports betting?", "Will Polymarket launch a token?"] {
        let report = asked.replace("Will ", "Lawmakers ask whether ").replace("sports", "online");
        assert!(!repeats_market(asked, &page("news.org/a", &report)), "{report}");
    }
    // Known publishers are trusted, and so are the forecasters that the political searches ask for.
    for tier in [SourceTier::OfficialPrimary, SourceTier::ExpertAnalysis, SourceTier::PremiumNews] {
        let asked_again = SearchSource { source_tier: tier, ..page("a.org/a", HOUSE) };
        assert!(!repeats_market(HOUSE, &asked_again), "{tier}");
    }
}

#[test]
fn copies_take_no_place_whatever_their_number_and_order() {
    for asked in [CEASEFIRE, CUBA, INVASION, FED, BITCOIN, OPENAI, FRANCE, CITY, CHESS, UFO] {
        let copies = COPIES.iter().filter(|(question, ..)| *question == asked);
        let copies: Vec<_> = copies.map(|(_, address, title)| page(address, title)).collect();
        let reports: Vec<_> = REPORTS.iter().filter(|(question, _)| *question == asked).collect();
        // Copies come first and fill more than half of the results.
        let mut all: Vec<_> = copies.iter().cycle().take(12).cloned().collect();
        all.extend(
            reports.iter().enumerate().map(|(at, (_, title))| page(&format!("news{at}.org/a"), title)),
        );
        let mut found = kept(&Web { news: all.clone(), all: all.clone() }, asked);
        let mut wanted: Vec<_> = reports.iter().map(|(_, title)| title.to_string()).collect();
        found.sort();
        wanted.sort();
        assert_eq!(found, wanted, "{asked}");

        // The same holds for every kind of question.
        for (template, sites) in [
            (TemplateKey::LegalCase, json!(["justice.gov"])),
            (TemplateKey::MacroPolicy, json!(["bls.gov"])),
            (TemplateKey::OfficialEvent, json!(["sec.gov"])),
        ] {
            let rules = rules(asked, ClaimFamily::GenericManual);
            let rules = RuleParse { template_detected: template, official_domains: sites, ..rules };
            let web = Web { news: all.clone(), all: all.clone() };
            assert_eq!(find(&web, &Topic::new(&rules), asked, false).0.len(), wanted.len(), "{template}");
        }
    }
}

#[test]
fn most_places_belong_to_the_news() {
    // Each page of the general search has more words of the question than any report.
    let general =
        |at| page(&format!("site{at}.org/a"), &format!("Effective ceasefire of US and Iran, part {at}"));
    let report = |at| page(&format!("news{at}.org/a"), &format!("Iran holds talks, day {at}"));
    let web = |news, all| Web { news: (0..news).map(report).collect(), all: (0..all).map(general).collect() };
    let count = |web: &Web| {
        let found = kept(web, CEASEFIRE);
        let news = found.iter().filter(|title| title.contains("talks")).count();
        (news, found.len() - news)
    };
    assert_eq!(count(&web(9, 9)), (4, 2));
    // What one kind leaves free, the other fills.
    assert_eq!(count(&web(1, 9)), (1, 5));
    assert_eq!(count(&web(9, 1)), (5, 1));
    assert_eq!(count(&web(0, 0)), (0, 0));

    // Official sites, courts and forecasters get half.
    let rules = rules(HOUSE, ClaimFamily::NarrativeManual);
    let web = Web {
        news: (0..9)
            .map(|at| page(&format!("news{at}.org/a"), &format!("House midterms, day {at}")))
            .collect(),
        all: (0..9)
            .map(|at| page(&format!("site{at}.org/a"), &format!("Republicans win house, {at}")))
            .collect(),
    };
    let (found, _) = find(&web, &Topic::new(&rules), HOUSE, false);
    let news = found.iter().filter(|page| page.url.contains("news")).count();
    assert_eq!((news, found.len()), (3, 6));
}

#[test]
fn news_is_ranked_by_its_subject_and_its_age() {
    let aged = |host: &str, title: &str, days| SearchSource {
        published_at: Some(py::now() - TimeDelta::days(days)),
        ..page(&format!("{host}/a"), title)
    };
    let news = vec![
        aged("a.org", "Storm hits the coast", 0),
        aged("b.org", "Iran ceasefire: old report", 25),
        page("c.org/a", "Iran ceasefire: no date"),
        aged("d.org", "Iran ceasefire: report of today", 0),
        aged("e.org", "Ceasefire continues in another war", 0),
        aged("f.org", "Iran opens a museum", 6),
    ];
    let found = kept(&Web { news, all: vec![] }, CEASEFIRE);
    let wanted = [
        "Iran ceasefire: report of today",
        "Iran opens a museum",
        "Iran ceasefire: old report",
        "Iran ceasefire: no date",
    ];
    assert_eq!(found, wanted, "nothing without a name from the question");

    // The search may know a name that the question only abbreviates.
    let rules = rules("Will NVDA close above $200?", ClaimFamily::GenericManual);
    let mut topic = Topic::new(&rules);
    let web = Web { news: vec![page("a.org/a", "Nvidia shares rise")], all: vec![] };
    assert_eq!(find(&web, &topic, &rules.question_text, false).0.len(), 0);
    topic.query = "Nvidia shares price".into();
    assert_eq!(find(&web, &topic, &rules.question_text, false).0.len(), 1);
}

#[test]
fn stories_of_the_same_moment_keep_the_order_of_the_search() {
    let story = |at: i64| SearchSource {
        published_at: Some(py::now() - TimeDelta::hours(1) + TimeDelta::microseconds(at)),
        ..page(&format!("site{at}.org/a"), &format!("Bitcoin price falls, part {at}"))
    };
    let web = |all| match all {
        true => Web { news: vec![], all: (0..4).map(story).collect() },
        false => Web { news: (0..4).map(story).collect(), all: vec![] },
    };
    let expected: Vec<_> = (0..4).map(|at| format!("Bitcoin price falls, part {at}")).collect();
    assert_eq!(kept(&web(false), BITCOIN), expected);
    assert_eq!(kept(&web(true), BITCOIN), expected);
}

#[test]
fn one_story_or_one_site_does_not_fill_the_places() {
    let story = "Iran truce holds";
    let mut news: Vec<_> =
        (0..6).map(|at| page(&format!("www.a.org/{at}"), &format!("Iran, part {at}"))).collect();
    news.extend(["b.org/1", "c.org/1", "c.org/1", "d.org/1"].map(|address| page(address, story)));
    let web = |news: &[SearchSource]| Web { news: news.to_vec(), all: news.to_vec() };
    // The last places go to the same site only because nothing else is left.
    let wanted = ["Iran, part 0", "Iran, part 1", story, "Iran, part 2", "Iran, part 3", "Iran, part 4"];
    assert_eq!(kept(&web(&news), CEASEFIRE), wanted);
    news.extend(["e", "f", "g"].map(|host| page(&format!("{host}.org/1"), &format!("Iran by {host}"))));
    let found = kept(&web(&news), CEASEFIRE);
    assert_eq!(found, ["Iran, part 0", "Iran, part 1", story, "Iran by e", "Iran by f", "Iran by g"]);
}

#[test]
fn a_search_notes_what_it_found() {
    let rules = rules(CEASEFIRE, ClaimFamily::GenericManual);
    let copy = page("www.alphio.ai/a", "US-Iran effective ceasefire continues through...?");
    let web = Web { news: vec![copy.clone(), page("a.org/a", "Iran truce holds")], all: vec![copy] };
    let (_, searches) = find(&web, &Topic::new(&rules), CEASEFIRE, false);
    let seen: Vec<_> = searches.iter().map(Searched::event).map(|e| (e.result_mode, e.detail)).collect();
    let query = "US Iran effective ceasefire continues";
    let detail = |topic, found, kept| {
        json!({
            "query": query, "topic": topic, "only_sites": null, "found": found,
            "rejected": 1, "rejected_sites": ["alphio.ai"], "kept": kept,
        })
    };
    use ExecutionResultMode::*;
    assert_eq!(seen, [(Model, detail("news", 2, 1)), (Model, detail("general", 1, 0))]);

    let modes = |client: &FakeSearch| {
        let (found, searches) = find(client, &Topic::new(&rules), CEASEFIRE, false);
        assert_eq!(found, []);
        searches.iter().map(|one| (one.event().result_mode, one.error)).collect::<Vec<_>>()
    };
    assert_eq!(modes(&FakeSearch::default()), [(Skipped, None); 2]);
    let is_down = FakeSearch { is_down: true, ..FakeSearch::default() };
    assert_eq!(modes(&is_down), [(Failed, Some("ReadTimeout")); 2]);
}

/// Paywalled articles take no place either, unless the user asked for them.
#[test]
fn paywalled_results_leave_room_for_others() {
    let rules = rules(CEASEFIRE, ClaimFamily::NarrativeManual);
    let mut results: Vec<_> = (0..4)
        .map(|at| {
            let page = page(&format!("{at}.wsj.com/a"), &format!("Iran keeps the ceasefire, day {at}"));
            SearchSource { source_tier: SourceTier::PremiumNews, ..page }
        })
        .collect();
    results.push(page("news.org/a", "Iran truce holds"));
    let client = FakeSearch { results, is_down: false };
    let count = |with_premium| find(&client, &Topic::new(&rules), CEASEFIRE, with_premium).0.len();
    assert_eq!((count(false), count(true)), (1, 5));
}

#[test]
fn a_page_about_the_case_beats_one_that_only_names_a_party() {
    let rules = rules(LAWSUIT, ClaimFamily::LegalCase);
    let relevant = result(
        "https://example.com/anthropic-dod",
        "Anthropic wins preliminary injunction in DOD fight",
        "A federal judge granted Anthropic's request for a preliminary injunction against the Department of Defense.",
        SourceTier::ReputableNews,
    );
    let other = result(
        "https://example.com/google",
        "U.S. and Plaintiff States v. Google LLC",
        "Google cited an Anthropic amicus brief in a separate antitrust case.",
        SourceTier::OfficialPrimary,
    );
    let topic = Topic::new(&rules);
    assert!(search_relevance(&topic, &relevant) > search_relevance(&topic, &other));
}

/// Web pages that say when they were published. Counts how many are read.
struct Dated {
    now: DateTime<Utc>,
    days: Vec<(&'static str, i64)>,
    read: Mutex<Vec<String>>,
}

impl PageReader for Dated {
    fn read(&self, url: &str) -> Option<WebPage> {
        self.read.lock().unwrap().push(url.into());
        let days = self.days.iter().find(|(host, _)| url.contains(host)).map(|(_, days)| *days);
        let published_at = days.map(|days| self.now - TimeDelta::days(days));
        Some(WebPage { text: Some(format!("Text of {url}")), published_at })
    }
}

/// The search service says that every story is from today.
fn of_today(host: &str, title: &str) -> SearchSource {
    SearchSource { published_at: Some(py::now()), ..page(&format!("{host}/a"), title) }
}

#[test]
fn the_date_on_the_page_decides_about_its_place() {
    // Stories of the same moment keep their order.
    ib_core::testing::stop_clock(py::now());
    let rules = rules(CEASEFIRE, ClaimFamily::GenericManual);
    // The old stories fit the search best and come first.
    let old = ["old1.org", "old2.org", "old3.org", "old4.org"];
    let mut news: Vec<_> =
        old.iter().map(|host| of_today(host, &format!("US Iran effective ceasefire over, {host}"))).collect();
    let new = ["new1.org", "new2.org", "new3.org"];
    news.extend(new.iter().map(|host| of_today(host, &format!("Iran talks resume, {host}"))));
    news.push(of_today("undated.org", "Iran talks continue"));
    let all =
        (0..4).map(|at| page(&format!("site{at}.org/a"), &format!("US Iran effective ceasefire, part {at}")));
    let web = Web { news, all: all.collect() };
    let pages = Dated {
        now: py::now(),
        days: old.map(|host| (host, 174)).into_iter().chain(new.map(|host| (host, 1))).collect(),
        read: Mutex::default(),
    };
    let topic = Topic::new(&rules);
    let hosts = |kept: &[(SearchSource, Option<WebPage>)]| -> Vec<String> {
        kept.iter().map(|(page, _)| page.domain.clone().unwrap()).collect()
    };
    let (kept, searches) = search(&web, Some(&pages), &topic, CEASEFIRE, false).unwrap();
    assert_eq!(hosts(&kept)[..4], ["undated.org", "new1.org", "new2.org", "new3.org"]);
    assert!(hosts(&kept)[4..].iter().all(|host| host.starts_with("site")), "{:?}", hosts(&kept));
    assert_eq!(searches.iter().map(|one| one.kept).collect::<Vec<_>>(), [4, 2]);
    // Two pages are read for each place, each of them once, and their text is handed on.
    let mut read = pages.read.into_inner().unwrap();
    read.sort();
    read.dedup();
    assert_eq!(read.len(), 12);
    assert_eq!(kept[0].1.as_ref().unwrap().text.as_deref(), Some("Text of https://undated.org/a"));

    // The source keeps both dates, and the models learn which one is only from the search.
    let details =
        |at: usize| (&kept[at].0.metadata_json["date_from"], &kept[at].0.metadata_json["search_date"]);
    let today = json!(py::isoformat(web.news[7].published_at.unwrap()));
    assert_eq!((details(0).0, details(1).0), (&json!("search"), &json!("page")));
    assert!(details(1).1.is_string() && details(0).1 == &today);
    assert!(kept[1].0.published_at < kept[0].0.published_at);

    // Without the pages the old stories win, as they did.
    let (kept, _) = search(&web, None, &topic, CEASEFIRE, false).unwrap();
    assert!(hosts(&kept)[..4].iter().all(|host| host.starts_with("old")), "{:?}", hosts(&kept));
}

#[test]
fn an_old_page_of_the_general_search_gives_way_to_a_new_one() {
    let aged = |host: &str, title: &str, days| SearchSource {
        published_at: Some(py::now() - TimeDelta::days(days)),
        ..page(&format!("{host}/a"), title)
    };
    let all = vec![
        aged("a.org", "Bitcoin dip: what happened", 700),
        aged("b.org", "Bitcoin dip: what now", 3),
        page("c.org/a", "Bitcoin dip: no date"),
    ];
    assert_eq!(
        kept(&Web { news: vec![], all }, BITCOIN),
        ["Bitcoin dip: no date", "Bitcoin dip: what now", "Bitcoin dip: what happened"]
    );
}

#[test]
fn the_same_event_of_an_earlier_year_gives_way_to_news_about_this_one() {
    let aged = |host: &str, title: &str, days| SearchSource {
        published_at: Some(py::now() - TimeDelta::days(days)),
        ..page(&format!("{host}/a"), title)
    };
    let all = vec![
        aged("a.org", "US CPI inflation accelerates to 3.4% in December", 1080),
        aged("b.org", "US CPI inflation cools as gasoline falls", 20),
    ];
    let question = "Will US CPI inflation for December be 3.4% or higher year over year?";
    assert_eq!(
        kept(&Web { news: vec![], all }, question),
        ["US CPI inflation cools as gasoline falls", "US CPI inflation accelerates to 3.4% in December"]
    );
}

#[test]
fn a_dot_after_the_host_does_not_make_another_site() {
    let bls = |at: usize| {
        let host = if at == 0 { "www.bls.gov." } else { "www.bls.gov" };
        page(&format!("{host}/{at}"), &format!("Inflation rate in December, table {at}"))
    };
    let other = |at| page(&format!("news{at}.org/a"), &format!("Inflation rate for December, part {at}"));
    let web =
        Web { news: (0..3).map(other).collect(), all: (0..3).map(bls).chain((3..6).map(other)).collect() };
    let found = kept(&web, "Will the inflation rate for December be 3.4% or higher?");
    assert_eq!(found.iter().filter(|title| title.contains("table")).count(), 2, "{found:?}");
}
