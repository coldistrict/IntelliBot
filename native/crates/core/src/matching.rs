//! How well a public market fits a claim someone typed.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::ports::MarketRecord;
use crate::py;

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "at", "be", "by", "for", "from", "in", "is", "it", "of", "on", "or", "the", "this",
    "to", "will", "with", "meeting", "next", "market",
];
const JURISDICTIONS: &[(&str, &[&str])] = &[
    ("us_federal_reserve", &["federal reserve", "fomc", "us fed", "u.s. fed"]),
    ("colombia_central_bank", &["colombia", "banco de la republica", "banco de la república"]),
    ("european_central_bank", &["european central bank", "ecb", "eurozone"]),
    ("bank_of_england", &["bank of england", "boe", "united kingdom", "uk central bank"]),
];

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}
pattern!(SEPARATORS, r"[^a-z0-9+]+");
pattern!(THRESHOLD, r"\b(\d{1,4})\s*(\+?)\s*(?:bps|basis points?)\b");
pattern!(YEAR, r"\b(20\d{2})\b");
// Near-identical titles can resolve in different months or at different price
// thresholds. Shared words in the event rules cannot resolve that.
pattern!(
    LANDMARK,
    concat!(
        r"\b(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|",
        r"aug(?:ust)?|sep(?:tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?|",
        r"\d+(?:\.\d+)?[kmb]?|not|above|below|under|over|increase|decrease|",
        r"cut|hike|raise|lower|win|lose|rise|fall|pass|fail|before|after)\b"
    )
);

#[derive(Clone, Debug, PartialEq)]
pub struct Assessment {
    pub score: f64,
    pub reason_codes: Vec<&'static str>,
    pub auto_link: bool,
    pub confidence: &'static str,
}

fn normalized(text: &str) -> String {
    SEPARATORS.replace_all(&text.to_lowercase(), " ").trim().to_string()
}

fn terms(text: &str) -> BTreeSet<String> {
    normalized(text)
        .split_whitespace()
        .filter(|term| term.len() > 2 && !STOPWORDS.contains(term))
        .map(str::to_string)
        .collect()
}

fn jurisdictions(text: &str) -> BTreeSet<&'static str> {
    let text = normalized(text);
    JURISDICTIONS
        .iter()
        .filter(|(_, aliases)| aliases.iter().any(|alias| text.contains(&normalized(alias))))
        .map(|(key, _)| *key)
        .collect()
}

/// "50+ bps" and "50 bps" are separate outcomes, so the plus sign stays.
fn thresholds(text: &str) -> BTreeSet<String> {
    THRESHOLD.captures_iter(&text.to_lowercase()).map(|found| format!("{}{}", &found[1], &found[2])).collect()
}

fn years(text: &str) -> BTreeSet<String> {
    YEAR.captures_iter(text).map(|found| found[1].to_string()).collect()
}

fn landmarks(text: &str) -> BTreeSet<String> {
    let text = text.to_lowercase().replace(',', "");
    LANDMARK.find_iter(&text).map(|found| found.as_str().to_string()).collect()
}

pub fn assess(claim: &str, record: &MarketRecord) -> Assessment {
    let candidate = format!(
        "{} {} {}",
        record.title,
        record.description.as_deref().unwrap_or_default(),
        record.rules_text.as_deref().unwrap_or_default()
    );
    let claim_terms = terms(claim);
    let share = |other: BTreeSet<String>| {
        claim_terms.intersection(&other).count() as f64 / claim_terms.len().max(1) as f64
    };
    let mut score = share(terms(&candidate)) * 0.65 + share(terms(&record.title)) * 0.35;
    let mut reasons = Vec::new();
    let mut disqualified = false;

    let (ours, theirs) = (jurisdictions(claim), jurisdictions(&candidate));
    if !ours.is_empty() && !theirs.is_empty() {
        if ours.is_disjoint(&theirs) {
            reasons.push("jurisdiction_mismatch");
            disqualified = true;
        } else {
            reasons.push("jurisdiction_match");
            score += 0.18;
        }
    } else if ours != theirs {
        reasons.push("jurisdiction_missing");
        score -= 0.12;
    }

    let ours = thresholds(claim);
    // Fed rules explain rounding with example figures that are not this market's outcome.
    // Trust the title first. Use the rules only to catch a threshold that a differently
    // worded claim leaves out.
    let mut theirs = thresholds(&record.title);
    if theirs.is_empty() && normalized(claim) != normalized(&record.title) {
        theirs = thresholds(&candidate);
    }
    if !theirs.is_empty() && ours.is_empty() {
        reasons.push("outcome_threshold_missing");
        disqualified = true;
    } else if !ours.is_empty() && ours != theirs {
        reasons.push("outcome_threshold_mismatch");
        disqualified = true;
    } else if !ours.is_empty() {
        reasons.push("outcome_threshold_match");
        score += 0.08;
    }

    let (ours, theirs) = (years(claim), years(&candidate));
    if !ours.is_empty() && !theirs.is_empty() && ours.is_disjoint(&theirs) {
        reasons.push("deadline_year_mismatch");
        disqualified = true;
    } else if !ours.is_empty() && ours == theirs {
        reasons.push("deadline_year_match");
        score += 0.05;
    }

    if landmarks(claim) != landmarks(&record.title) {
        reasons.push("different_terms");
        disqualified = true;
    }
    let mut score = py::round(score.clamp(0.0, 1.0), 4);
    let (confidence, auto_link) = if disqualified {
        // Keep plausible alternatives available for manual selection, but never rank a
        // conflicting threshold or date above an eligible exact title.
        score = score.min(0.69);
        ("low", false)
    } else if score >= 0.78 {
        ("high", true)
    } else if score >= 0.50 {
        reasons.push("confirmation_required");
        ("medium", false)
    } else {
        ("low", false)
    };
    if reasons.is_empty() {
        reasons.push("lexical_similarity_only");
    }
    Assessment { score, reason_codes: reasons, auto_link, confidence }
}

/// The same tie and eligibility rules for previews and for actual runs.
pub fn rank(claim: &str, records: Vec<MarketRecord>) -> Vec<(Assessment, MarketRecord)> {
    // A repeated market keeps its first place and its last details.
    let mut unique: Vec<MarketRecord> = Vec::new();
    for record in records.into_iter().filter(|record| !record.polymarket_id.is_empty()) {
        match unique.iter_mut().find(|known| known.polymarket_id == record.polymarket_id) {
            Some(known) => *known = record,
            None => unique.push(record),
        }
    }
    let now = py::now();
    let mut ranked: Vec<_> = unique
        .into_iter()
        .filter(|record| {
            record.status.as_deref() == Some("active") && record.expiry_at.is_none_or(|expiry| expiry > now)
        })
        .map(|record| (assess(claim, &record), record))
        .filter(|(assessment, _)| assessment.score >= 0.5)
        .collect();
    ranked.sort_by(|a, b| b.0.score.total_cmp(&a.0.score));
    if let [first, second, ..] = ranked.as_mut_slice()
        && first.0.score - second.0.score < 0.08
        && first.0.auto_link
    {
        first.0.auto_link = false;
        first.0.confidence = "medium";
        first.0.reason_codes.push("ambiguous_match");
    }
    ranked
}
