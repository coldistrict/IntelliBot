use std::time::{Duration, Instant};

use ib_core::ports::PageReader;

use super::server::{Answer, Server};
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
    let read = |path: &str| WebPages::new(true).read(&format!("{}{path}", server.url));
    assert_eq!(read("/moved").as_deref(), Some(TEXT));
    assert_eq!(read("/plain").as_deref(), Some("Plain words."));
    for path in ["/pdf", "/loop", "/missing"] {
        assert_eq!(read(path), None, "{path}");
    }
    assert!(server.asked()[0].headers["user-agent"].contains("PolymarketCopilot/0.1"));
    assert_eq!(WebPages::new(false).read(&format!("{}/plain", server.url)), None);
}
