//! Reading and comparing text. The results decide which evidence counts, so every
//! function treats characters and white space as Python did.

use std::collections::HashSet;
use std::sync::LazyLock;

use ib_core::py;
use regex::{NoExpand, Regex};

use crate::cues;

const MAX_DOCUMENT_CHARS: usize = 18_000;
/// The months and their short forms, for patterns.
pub const MONTHS: &str = "jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?";

/// A pattern whose `\s` also matches four old control characters, as in Python.
pub fn regex(pattern: &str) -> Regex {
    Regex::new(&pattern.replace(r"\s", r"[\s\x1c-\x1f]")).expect("a valid pattern")
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| crate::text::regex($text));
    };
}
pub(crate) use pattern;

pub type Terms = HashSet<String>;

pub fn has_any(text: &str, cues: &[&str]) -> bool {
    cues.iter().any(|cue| text.contains(cue))
}

pub fn count(text: &str, cues: &[&str]) -> usize {
    cues.iter().filter(|cue| text.contains(*cue)).count()
}

/// The phrase as whole words, with any white space between them. `text` is in lower case.
pub fn has_phrase(text: &str, phrases: &[&str]) -> bool {
    let is_part = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let follows = |rest: &str, phrase: &str| {
        let mut rest = rest;
        for (index, word) in phrase.split(' ').enumerate() {
            let next = rest.trim_start_matches(py::is_space);
            if index > 0 && next.len() == rest.len() {
                return false;
            }
            let Some(after) = (if index > 0 { next } else { rest }).strip_prefix(word) else { return false };
            rest = after;
        }
        !rest.starts_with(is_part)
    };
    phrases.iter().any(|phrase| {
        let first = phrase.split(' ').next().unwrap_or_default();
        text.match_indices(first)
            .any(|(start, _)| !text[..start].ends_with(is_part) && follows(&text[start..], phrase))
    })
}

/// White space becomes single spaces.
pub fn squash(text: &str) -> String {
    py::words(text).collect::<Vec<_>>().join(" ")
}

/// Join the parts as paragraphs and tidy the white space.
pub fn normalize(parts: &[Option<&str>]) -> String {
    pattern!(SPACES, r"[ \t]+");
    pattern!(BLANK_LINES, r"\n{3,}");
    let parts: Vec<_> =
        parts.iter().flatten().map(|part| py::strip(part)).filter(|p| !p.is_empty()).collect();
    let text = parts.join("\n\n").replace("\r\n", "\n").replace('\r', "\n");
    let text = SPACES.replace_all(&text, " ");
    let text = BLANK_LINES.replace_all(&text, "\n\n");
    py::strip(py::first(&text, MAX_DOCUMENT_CHARS)).to_string()
}

/// Write short names in full, so that a question about the "DOD" finds the "Pentagon".
pub fn expand(text: &str) -> String {
    static ALIASES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"(?i)\bdod\b", "department of defense pentagon department of war"),
            (r"(?i)\bdept\.?\s+of defense\b", "department of defense pentagon department of war"),
            (r"(?i)\bdepartment of war\b", "department of defense pentagon"),
            (r"(?i)\bpentagon\b", "department of defense dod department of war"),
            (r"(?i)\bscotus\b", "supreme court"),
            (r"(?i)\beo\b", "executive order"),
        ]
        .map(|(alias, full)| (regex(alias), full))
        .into()
    });
    let mut text = text.to_string();
    for (alias, full) in ALIASES.iter() {
        if let std::borrow::Cow::Owned(changed) = alias.replace_all(&text, NoExpand(full)) {
            text = changed;
        }
    }
    text
}

pub fn expand_lower(text: &str) -> String {
    expand(text).to_lowercase()
}

/// The words that say what a text is about, each also in the singular.
pub fn terms(text: &str) -> Terms {
    let text = text.to_lowercase();
    let mut terms = Terms::new();
    for term in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if term.len() < 3 || cues::STOPWORDS.contains(&term) {
            continue;
        }
        if term.ends_with("ies") && term.len() > 5 {
            terms.insert(format!("{}y", &term[..term.len() - 3]));
        } else if term.ends_with('s') && term.len() > 3 && !term.ends_with("ss") {
            terms.insert(term[..term.len() - 1].to_string());
        }
        terms.insert(term.to_string());
    }
    terms
}

pub fn shared(a: &Terms, b: &Terms) -> usize {
    a.intersection(b).count()
}

/// Split where one sentence ends and another begins.
pub fn sentences(text: &str) -> Vec<&str> {
    pattern!(END, r#"[.!?](\s+)[A-Z0-9"']"#);
    let gaps = END.captures_iter(text).filter_map(|found| found.get(1)).map(|gap| gap.range());
    pieces(text, gaps).into_iter().map(py::strip).filter(|piece| !piece.is_empty()).collect()
}

/// Split after every full stop, question mark or exclamation mark, and at every line end.
pub fn statements(text: &str) -> Vec<&str> {
    pattern!(END, r"[.!?](\s+)|(\n+)");
    let gaps = END.captures_iter(text).filter_map(|found| found.get(1).or(found.get(2)));
    pieces(text, gaps.map(|gap| gap.range()))
}

fn pieces(text: &str, gaps: impl Iterator<Item = std::ops::Range<usize>>) -> Vec<&str> {
    let mut start = 0;
    let mut pieces = Vec::new();
    for gap in gaps {
        pieces.push(&text[start..gap.start]);
        start = gap.end;
    }
    pieces.push(&text[start..]);
    pieces
}

/// The host of an address, with its port if it has one.
pub fn domain(url: Option<&str>) -> Option<String> {
    let url: String = url?.trim_start_matches(|c| c <= ' ').replace(['\t', '\r', '\n'], "");
    let is_scheme = |scheme: &str| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    };
    let rest = url.split_once(':').filter(|(scheme, _)| is_scheme(scheme)).map_or(&*url, |(_, rest)| rest);
    let host = rest.strip_prefix("//")?.split(['/', '?', '#']).next()?;
    // "www.bls.gov." is the same site as "www.bls.gov".
    Some(host.trim_end_matches('.').to_lowercase()).filter(|host| !host.is_empty())
}
