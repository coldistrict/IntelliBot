use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use ib_core::ports::{PageReader, WebPage};
use ib_core::py;

use super::server::{Answer, Server};
use crate::dates::published;
use crate::pages::{WebPages, main_text};

const ARTICLE: &str = r#"<!DOCTYPE html><html><head><title>Tab title</title><style>.a{}</style></head>
<body class="has-sidebar"><nav><a href="/">Home</a></nav><div id="cookie-banner"><p>We use cookies.</p></div>
<main><article><h1>Fed holds rates</h1><p class="byline">By Maria Lopez</p>
<p>The committee left its range unchanged &mdash; as <a href="/x">expected</a> by most
   economists.<sup class="reference">[1]</sup> It will meet again in January to review new data on prices and jobs.</p>
<div class="ad-slot">Advertisement</div><script>if (1 < 2) document.write("<p>ad</p>")</script>
<h2>What comes next</h2><ul><li>Payrolls on Friday<li><p>Prices next week</p></ul>
<table><tr><td>CPI</td><td>2.9%</td></tr></table>
<p>Two members dissented, preferring a cut of a quarter of a percentage point, the statement said.</p>
<h3>Related</h3><p><a href="/a">Why mortgage rates may stay high</a></p></article></main>
<footer><p>All rights reserved.</p></footer></body></html>"#;

const TEXT: &str = "Fed holds rates
The committee left its range unchanged — as expected by most economists. It will meet again in January to review new data on prices and jobs.
What comes next
- Payrolls on Friday
- Prices next week
Two members dissented, preferring a cut of a quarter of a percentage point, the statement said.";

fn day(year: i32, month: u32, day: u32) -> Option<DateTime<Utc>> {
    Some(NaiveDate::from_ymd_opt(year, month, day)?.and_time(NaiveTime::MIN).and_utc())
}

#[test]
fn an_article_is_read_without_the_clutter_around_it() {
    assert_eq!(main_text(ARTICLE).unwrap(), TEXT);
}

#[test]
fn an_old_page_keeps_the_text_of_its_layout_table() {
    let text =
        main_text("<table><tr><td><a>Home</a><td><b>Justices hear arguments</b><br><br>They sat.</table>");
    assert_eq!(text.unwrap(), "Justices hear arguments\nThey sat.");
    assert_eq!(main_text("Only plain words."), None);
    assert_eq!(main_text("<rss><item><title>News</title></item></rss>"), None);
}

#[test]
fn characters_that_are_never_seen_are_dropped() {
    let text =
        main_text("<p>States sought to en\u{ad}join\u{200b} the or\u{ad} der&nbsp;today.</p>").unwrap();
    assert_eq!(text, "States sought to enjoin the or der today.");
}

#[test]
fn the_paragraphs_of_a_short_article_come_twice_as_in_python() {
    let page = |count| format!("<article><h1>Title</h1><p>{}</p></article>", "x".repeat(count));
    let (short, long) = ("x".repeat(243), "x".repeat(244));
    assert_eq!(main_text(&page(243)).unwrap(), format!("Title\n{short}\n{short}"));
    assert_eq!(main_text(&page(244)).unwrap(), format!("Title\n{long}"));
    assert_eq!(main_text(&format!("<p>{short}</p>")).unwrap(), short);
}

#[test]
fn a_data_page_keeps_its_latest_value() {
    let page = r#"<div id="meta-row"><p class="series-meta-label">Observations</p><div>
        <span class="series-meta-value">Nov 2026:</span> <span class="series-meta-value">3.88</span></div></div>
        <div class="post-meta">By someone</div><p>The rate at which banks lend to each other overnight.</p>"#;
    let text = main_text(page).unwrap();
    assert_eq!(text, "Observations\nNov 2026: 3.88\nThe rate at which banks lend to each other overnight.");
}

#[test]
fn a_hostile_page_cannot_exhaust_the_reader() {
    let start = Instant::now();
    for part in ["<div>", "<b><p>x", "<ul><li>word ", "</span><div>", "<!--", "<table><td>"] {
        main_text(&part.repeat(300_000 / part.len()));
    }
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn only_readable_pages_are_downloaded() {
    let server = Server::new(|asked| {
        let answer = |status, headers: &str, body: &str| Answer {
            status,
            headers: format!("{headers}\r\n"),
            body: body.into(),
        };
        match asked.path.as_str() {
            "/moved" => answer(302, "Location: /article", ""),
            "/article" => answer(200, "Content-Type: text/html; charset=utf-8", ARTICLE),
            "/plain" => answer(200, "Content-Type: text/plain", "Plain words."),
            "/pdf" => answer(200, "Content-Type: application/pdf", "<p>Not a page</p>"),
            "/loop" => answer(302, "Location: /loop", ""),
            _ => answer(404, "Content-Type: text/html", "<p>Not found</p>"),
        }
    });
    let page = |path: &str| WebPages::new(true).read(&format!("{}{path}", server.url)).unwrap();
    let read = |path: &str| page(path).text;
    assert_eq!(read("/moved").as_deref(), Some(TEXT));
    assert_eq!(read("/plain").as_deref(), Some("Plain words."));
    for path in ["/pdf", "/loop", "/missing"] {
        assert_eq!(page(path), WebPage::default(), "{path}");
    }
    // The address of a page that sends robots away still has its date.
    assert_eq!(page("/2026/11/28/iran").published_at, day(2026, 11, 28));
    assert!(server.asked()[0].headers["user-agent"].contains("PolymarketCopilot/0.1"));
    assert_eq!(WebPages::new(false).read(&format!("{}/plain", server.url)), None);
}

/// The forms in which real sites give the date of a story.
#[test]
fn a_page_says_when_it_was_published() {
    let meta = |name: &str, content: &str| format!(r#"<head><meta {name} content="{content}"></head>"#);
    let data = |json: &str| format!(r#"<script type="application/ld+json">{json}</script>"#);
    let july = day(2026, 7, 8);
    for (html, expected) in [
        (meta(r#"property="article:published_time""#, "2026-07-08T00:00:00Z"), july),
        (meta(r#"name="published_at" class="swiftype""#, "2026-07-08T00:00:00"), july),
        (meta(r#"name="parsely-pub-date""#, "2026-07-08"), july),
        (meta(r#"name="DC.date.issued""#, "2026-07-08 02:00:00 +02:00"), july),
        (meta(r#"itemprop="datePublished""#, "Wed, 08 Jul 2026 00:00:00 GMT"), july),
        (meta(r#"name="publish-date""#, "July 8, 2026"), july),
        (r#"<time itemprop="datePublished" datetime="2026-07-08">Wednesday</time>"#.into(), july),
        (data(r#"{"@type": "NewsArticle", "datePublished": "2026-07-08T00:00:00-0000"}"#), july),
        (data("[{\"@type\": [\"ReportageNewsArticle\"],\n \"datePublished\":\n \"2026-07-08\"}]"), july),
        // The article is not the first object with a date. A related story lies deeper.
        (
            data(
                r#"{"@graph": [{"@type": "WebPage", "datePublished": "2020-01-01"},
                {"@type": "NewsArticle", "datePublished": "2026-07-08",
                 "hasPart": {"@type": "NewsArticle", "datePublished": "2026-01-01"}}]}"#,
            ),
            july,
        ),
        (
            data(r#"{"@type": "Organization"}"#)
                + &data(r#"{"@type": "VideoObject", "uploadDate": "2026-07-08"}"#),
            july,
        ),
        // An update, a plain date and a date in a list of stories are something else.
        (meta(r#"property="article:modified_time""#, "2026-12-01"), None),
        (meta(r#"name="lastPublishedDate""#, "2026-12-01"), None),
        (meta(r#"name="Date""#, "2026-12-01"), None),
        (r#"<time datetime="2026-12-01T00:00:00">Tuesday</time>"#.into(), None),
        (data("{broken"), None),
        // A date outside the life of the web is a mistake.
        (meta(r#"name="pubdate""#, "1970-01-01"), None),
        (meta(r#"name="pubdate""#, "2126-07-08"), None),
    ] {
        assert_eq!(published("https://news.org/a", &html, ""), expected, "{html}");
    }
    // An encyclopedia says when the entry was created.
    let entry = data(r#"{"@type": "Article", "datePublished": "2026-04-06"}"#);
    assert_eq!(published("https://en.wikipedia.org/wiki/War", &entry, ""), None);
}

#[test]
fn an_address_or_a_line_at_the_top_can_hold_the_date() {
    for (url, expected) in [
        ("https://news.org/2026/11/28/iran", day(2026, 11, 28)),
        ("https://news.org/world/2026-11-28-iran", day(2026, 11, 28)),
        ("https://bank.gov/press/bcreg20261128a.htm", day(2026, 11, 28)),
        ("https://news.org/story/2026/137-talks", None),
        ("https://news.org/a?day=2026-11-28", None),
        ("https://news.org/id/20261399", None),
        ("https://news.org/story-1202611289", None),
    ] {
        assert_eq!(published(url, "", ""), expected, "{url}");
    }
    let line = |text: &str| published("https://news.org/a", "", text);
    let july = day(2026, 7, 8);
    assert_eq!(
        line("Strikes resume\n5 months ago Wednesday, July 08 2026 Jul 8, 2026 1:10 PM in News\nText"),
        july
    );
    assert_eq!(line("Associated Press | 8 July 2026, 12:46 am"), july);
    assert_eq!(line("Published 2026-07-08 | Updated December 1, 2026"), july);
    let today = py::now().date_naive();
    for text in [
        &*format!("{}\nStrikes resume", today.format("%A, %B %-d, %Y")),
        "Last updated: July 8, 2026",
        "People look at a crater after the strike on the port of the city on Tuesday, June 30, 2026. (Photo: A)",
        "The talks began on June 30, 2026.",
        &*format!("{}July 8, 2026", "Text\n".repeat(40)),
    ] {
        assert_eq!(line(text), None, "{text}");
    }
}
