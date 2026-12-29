//! The day a web page was published, as the page itself says it. The date from a search service is
//! often the day on which it found the page.
//!
//! No date is better than a wrong one: today's date in a page header, the day of an update and the
//! dates of other stories do not count.

use std::sync::LazyLock;

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use html5gum::{Token, Tokenizer};
use ib_core::py;
use regex::Regex;
use serde_json::Value;

/// Names in `<meta>` tags besides those with "publi" in them. A plain `date` is often today.
const META: &[&str] = &[
    "dcdate",
    "dcdatecreated",
    "dcdateissued",
    "dctermscreated",
    "dctermsdate",
    "dctermsissued",
    "parselypubdate",
    "pubdate",
    "sailthrudate",
];
const NOT_FIRST: &[&str] = &["last", "modif", "updat", "expir"];
/// How far down the text its date can stand.
const DATELINE_LINES: usize = 12;
/// A date in a longer line belongs to a sentence or a caption.
const DATELINE_WORDS: usize = 12;

static WRITTEN_DAY: LazyLock<Regex> = LazyLock::new(|| {
    let month = "(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*";
    let day = r"(\d{1,2})(?:st|nd|rd|th)?";
    let pattern = format!(
        r"(?i)\b(?:{month}\.?\s+{day},?\s+(20\d\d)|{day}\s+{month}\.?,?\s+(20\d\d)|(20\d\d)-(\d\d)-(\d\d))\b"
    );
    Regex::new(&pattern).expect("a valid pattern")
});

/// `text` is the main text of the page.
pub fn published(url: &str, html: &str, text: &str) -> Option<DateTime<Utc>> {
    // An encyclopedia names the day on which an entry was created.
    if url.contains(".wikipedia.org/") {
        return None;
    }
    let marks = Marks::read(html);
    let from_data =
        || marks.data.iter().filter_map(data_date).min_by_key(|(rank, _)| *rank).map(|(_, time)| time);
    marks.meta.or_else(from_data).or_else(|| in_address(url)).or(marks.element).or_else(|| dateline(text))
}

/// Dates that a page gives to machines.
#[derive(Default)]
struct Marks {
    meta: Option<DateTime<Utc>>,
    /// Its JSON-LD blocks.
    data: Vec<Value>,
    /// An element that is marked as the date of publication.
    element: Option<DateTime<Utc>>,
}

impl Marks {
    fn read(html: &str) -> Self {
        let mut marks = Self::default();
        let mut block: Option<String> = None;
        let mut emitter = html5gum::DefaultEmitter::default();
        emitter.naively_switch_states(true);
        for Ok(token) in Tokenizer::new_with_emitter(html, emitter) {
            match token {
                Token::StartTag(tag) => {
                    let value = |name: &str| {
                        let value = tag.attributes.get(name.as_bytes())?;
                        Some(String::from_utf8_lossy(value).trim().to_string())
                    };
                    let is_published = value("itemprop").is_some_and(|name| {
                        ["datepublished", "uploaddate"].contains(&name.to_lowercase().as_str())
                    });
                    match &tag.name.0[..] {
                        b"script" => {
                            let kind = value("type").unwrap_or_default().to_lowercase();
                            block = kind.contains("ld+json").then(String::new);
                        }
                        b"meta" if marks.meta.is_none() => {
                            let name = value("property").or_else(|| value("name")).unwrap_or_default();
                            if is_published || names_publication(&name) {
                                marks.meta = value("content").and_then(|text| time(&text));
                            }
                        }
                        _ if marks.element.is_none() => {
                            let is_date = is_published || value("pubdate").is_some();
                            let date = is_date.then(|| value("datetime").or_else(|| value("content")));
                            marks.element = date.flatten().and_then(|text| time(&text));
                        }
                        _ => {}
                    }
                }
                Token::String(text) => {
                    if let Some(block) = &mut block {
                        block.push_str(&String::from_utf8_lossy(&text));
                    }
                }
                Token::EndTag(_) => {
                    // Line breaks inside a value are common, but not valid.
                    let text = block.take().map(|text| text.replace(['\n', '\r', '\t'], " "));
                    marks.data.extend(text.and_then(|text| serde_json::from_str(&text).ok()));
                }
                _ => {}
            }
        }
        marks
    }
}

fn names_publication(name: &str) -> bool {
    let name: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    META.contains(&name.as_str())
        || name.contains("publi") && !NOT_FIRST.iter().any(|part| name.contains(part))
}

/// The date of the page in a JSON-LD block, articles first. Objects inside others belong to other
/// stories, comments and pictures.
fn data_date(block: &Value) -> Option<(usize, DateTime<Utc>)> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_else(|| vec![value.clone()]);
    let objects = list(block).into_iter().flat_map(|item| [list(&item["@graph"]), vec![item]].concat());
    let dated = objects.filter_map(|object| {
        let kind = object["@type"].to_string();
        let is_story = ["Article", "Posting", "Report"].iter().any(|name| kind.contains(name));
        let date = object["datePublished"].as_str().or_else(|| object["uploadDate"].as_str())?;
        Some((usize::from(!is_story), time(date)?))
    });
    dated.min_by_key(|(rank, _)| *rank)
}

/// A date such as `/2026/12/29/`, `/2026-12-29-title` or `bcreg20261229a` in the address.
fn in_address(url: &str) -> Option<DateTime<Utc>> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = r"(?:^|\D)(20\d\d)(?:/(\d\d?)/(\d\d?)|-(\d\d)-(\d\d)|(\d\d)(\d\d))(?:\D|$)";
        Regex::new(pattern).expect("a valid pattern")
    });
    let path = url.split(['?', '#']).next()?.splitn(4, '/').nth(3)?;
    let found = DAY.captures(path)?;
    let part = |index: usize| found.get(index).and_then(|part| part.as_str().parse().ok());
    let (month, day) = (part(2).or(part(4)).or(part(6))?, part(3).or(part(5)).or(part(7))?);
    midnight(NaiveDate::from_ymd_opt(part(1)? as i32, month, day)?)
}

/// A line near the top that holds little more than a date. Many pages show today's date there, so
/// today proves nothing.
fn dateline(text: &str) -> Option<DateTime<Utc>> {
    let lines = text.lines().take(DATELINE_LINES).filter(|line| {
        let words = WRITTEN_DAY.replace_all(line, "").split_whitespace().filter(|w| w.len() > 1).count();
        words <= DATELINE_WORDS && !line.ends_with(['.', ')'])
    });
    let days = lines.flat_map(|line| {
        WRITTEN_DAY.captures_iter(line).filter_map(move |found| {
            let before = line[..found.get(0)?.start()].to_lowercase();
            let is_update = NOT_FIRST.iter().any(|part| before.contains(part));
            written(&found).filter(|_| !is_update)
        })
    });
    let day = days.into_iter().next()?;
    midnight(day).filter(|_| (py::now().date_naive() - day).num_days() > 1)
}

fn written(found: &regex::Captures) -> Option<NaiveDate> {
    let part = |index: usize| found.get(index).map(|part| part.as_str());
    if let (Some(year), Some(month), Some(day)) = (part(7), part(8), part(9)) {
        return NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    }
    let (month, day, year) = (part(1).or(part(5))?, part(2).or(part(4))?, part(3).or(part(6))?);
    NaiveDate::parse_from_str(&format!("{day} {} {year}", &month[..3]), "%d %b %Y").ok()
}

/// Every form in which publishers write a time. A day outside the life of the web is a mistake.
fn time(text: &str) -> Option<DateTime<Utc>> {
    static ZONE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s+([+-]\d\d:?\d\d)$").expect("a valid pattern"));
    let text = ZONE.replace(text.trim(), "$1");
    let written_day = || midnight(written(&WRITTEN_DAY.captures(&text)?)?);
    py::parse_time(&text)
        .or_else(|| Some(DateTime::parse_from_rfc2822(&text).ok()?.to_utc()))
        .or_else(written_day)
        .filter(is_possible)
}

fn midnight(day: NaiveDate) -> Option<DateTime<Utc>> {
    Some(day.and_time(NaiveTime::MIN).and_utc()).filter(is_possible)
}

fn is_possible(time: &DateTime<Utc>) -> bool {
    *time > DateTime::UNIX_EPOCH + Duration::days(365 * 25) && *time < py::now() + Duration::days(1)
}
