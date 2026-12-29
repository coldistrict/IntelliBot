//! How well a public market fits a claim someone typed.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use chrono::{Datelike, Month, Months, NaiveDate, TimeDelta};
use regex::{Captures, Regex};

use crate::ports::MarketRecord;
use crate::py;

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "at", "be", "by", "for", "from", "in", "is", "it", "of", "on", "or", "the", "this",
    "to", "will", "with", "meeting", "next", "market",
];
const JURISDICTIONS: &[(&str, &[&str])] = &[
    ("us_federal_reserve", &["federal reserve", "fomc", "fed"]),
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
pattern!(YEAR, r"\b(20\d{2})\b");
pattern!(WORD, r"[\p{L}\p{N}_+%≤€£¥]+");
/// Words that never change what is asked.
const FILLER: &[&str] = &["a", "an", "the", "its", "it", "in", "on", "at", "of", "for", "during", "this"];
/// Near-identical titles can ask for the opposite. These words, and every number and date, must
/// be the same on both sides.
const LANDMARKS: &[&str] = &[
    "not", "no", "never", "without", "above", "below", "increase", "decrease", "win", "lose", "pass", "fail",
    "exactly",
];

// A price or an amount: `$1.5 million`, `50+ bps`, `3% or more`.
pattern!(
    AMOUNT,
    concat!(
        r"(\$?)(\d+(?:\.\d+)?)(\+?)(?: ?(k|m|b|t|thousand|million|bn|billion|trillion)\b)?",
        r"(?: ?(%|percent\b|per cent\b)| ?(bps?\b|basis points?\b))?(\+?)",
        r"(?: or (?:(more|higher|above|greater|over)|(?:less|lower|below|fewer|under))\b)?"
    )
);
// `by the end of June 2027`, `31 December`, `2027-01-31`. Prices in dollars are matched only to
// leave them alone.
pattern!(
    DATE,
    concat!(
        r"\$ ?\d[\d.]*|",
        r"((?:\b(?:by|before|after|until|through|since|from|between|end|start|early|late|mid|of|the|in|on|at)\b[ -]+)*)",
        r"(?:\b(20[2-4]\d)-(0[1-9]|1[0-2])-(\d\d)\b|",
        r"(?:\b(\d{1,2})(?:st|nd|rd|th)? (?:of )?)?",
        r"\b(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|",
        r"sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\b\.?",
        r"(?: (\d{1,2})(?:st|nd|rd|th)?\b)?(?:,? (20[2-4]\d)\b)?|",
        r"\b(20[2-4]\d)\b)"
    )
);

fn rules(rules: &[(&str, &'static str)]) -> Vec<(Regex, &'static str)> {
    rules.iter().map(|(from, to)| (Regex::new(from).expect("a valid pattern"), *to)).collect()
}

/// Other ways to write the same thing, before dates and amounts are read. A wrong automatic link
/// is worse than none, so a line here must never change the meaning.
static SPELLINGS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    rules(&[
        (r"’", "'"),
        (r"\bwon't\b|n't\b", " not"),
        (r"'s\b", ""),
        (r",(\d{3})\b", "$1"),
        (r"([\s(])[-−](\d)", "$1 minus $2"),
        (r"\b([a-z])\.([a-z])\.", "$1$2"),
        (r"\bunited states\b|\busa\b", "us"),
        (r"\b(?:us )?(?:federal reserve|fomc)\b|\bus fed\b", "fed"),
        (r"\beuropean central bank\b", "ecb"),
        (r"\bbank of england\b", "boe"),
        (r"\bbank of japan\b", "boj"),
        (r"\bbtc\b", "bitcoin"),
        (r"\beth\b", "ethereum"),
        (r"\bthe price of\b|\bthere be\b", ""),
        (r"\bbe (out|\w+ed)\b", "$1"),
        (r"\binterest rates?\b|\brates\b", "rate"),
        // A meeting decides the rate that applies after it.
        (r"(\brate\b.*)\bafter ((?:the |its )?\w+(?: 20\d\d)? meeting)\b", "${1}at $2"),
        (r"\bone\b", "1"),
        (r"\btwo\b", "2"),
        (r"\bthree\b", "3"),
        (r"\bfour\b", "4"),
        (r"\bfive\b", "5"),
        (r"\bfirst\b", "1st"),
        (r"\bsecond\b", "2nd"),
        (r"\bthird\b", "3rd"),
    ])
});

/// The same for the words around amounts. "Hit" stays apart from "reach" and "dip to": a price
/// can hit a number from both sides.
static COMPARISONS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    rules(&[
        (r"(?:≥|>=|\bat least|\bno (?:less|fewer) than) ?(\d[\d_]*)", "${1}+"),
        (r"(?:<=|\bat most|\bno more than) ?(\d)", "≤$1"),
        (r"(?:>|\b(?:over|more than|greater than|higher than|exceeds?)) ?(\d)", "above $1"),
        (r"(?:<|\b(?:under|less than|fewer than|lower than)) ?(\d)", "below $1"),
        (r"\b(?:raises?|increases?|hikes?|rises?)\b", "increase"),
        (r"\b(?:cuts?|lowers?|decreases?|reduces?|falls?|drops?|declines?|dips?)\b", "decrease"),
        (r"\breach(?:es)? (\d)", "increase to $1"),
        (r"\bby ([\d_]+\+?bps)", "$1"),
        (r"\bto ([^\d≤])", "$1"),
    ])
});

/// What a question asks, apart from how it is worded.
#[derive(Clone, Debug, PartialEq)]
struct Meaning {
    words: Vec<String>,
    dates: Vec<When>,
}

#[derive(Clone, Debug, PartialEq)]
struct When {
    /// Such as `by`, `end` or `by end`. Empty for "in" and "on".
    limit: String,
    year: Option<i32>,
    month: Option<u32>,
    day: Option<u32>,
}

/// "Sánchez" is mostly typed as "Sanchez".
const ACCENTS: &[(&str, char)] = &[
    ("àáâãäåāăą", 'a'),
    ("çćč", 'c'),
    ("èéêëēęě", 'e'),
    ("ğ", 'g'),
    ("ìíîïīı", 'i'),
    ("ł", 'l'),
    ("ñńň", 'n'),
    ("òóôõöøő", 'o'),
    ("śşšș", 's'),
    ("ùúûüūůű", 'u'),
    ("źżž", 'z'),
];

fn lowercase(text: &str) -> String {
    let plain = |letter| ACCENTS.iter().find(|(from, _)| from.contains(letter)).map_or(letter, |(_, to)| *to);
    text.to_lowercase().chars().map(plain).collect()
}

fn replaced(text: String, rules: &[(Regex, &str)]) -> String {
    rules.iter().fold(text, |text, (from, to)| from.replace_all(&text, *to).into_owned())
}

fn amount(found: &Captures) -> String {
    let has = |group: usize| found.get(group).is_some_and(|part| !part.is_empty());
    let size = match found.get(4).map(|size| size.as_str()) {
        Some("k" | "thousand") => 1e3,
        Some("m" | "million") => 1e6,
        Some("b" | "bn" | "billion") => 1e9,
        Some("t" | "trillion") => 1e12,
        _ => 1.0,
    };
    let mut number = found[2].to_string();
    // Without a unit it can be a version, and 4.10 is not 4.1.
    if (has(1) || has(4) || has(5) || has(6))
        && let Ok(value) = number.parse::<f64>()
    {
        number = py::round(value * size, 6).to_string();
    }
    let unit = if has(5) {
        "%"
    } else if has(6) {
        "bps"
    } else {
        ""
    };
    let or_more = has(3) || has(7) || has(8);
    let or_less = !has(8) && found[0].contains(" or ");
    let (least, most) = (if or_more { "+" } else { "" }, if or_less { "≤" } else { "" });
    // The point would end a word.
    format!("{most}{}{least}{unit}", number.replace('.', "_"))
}

fn is_landmark(word: &str) -> bool {
    LANDMARKS.contains(&word) || word.contains(|letter: char| letter.is_ascii_digit())
}

impl Meaning {
    fn of(text: &str) -> Self {
        let text = replaced(format!(" {} ", lowercase(text)), &SPELLINGS);
        let mut dates = Vec::new();
        let text = DATE.replace_all(&text, |found: &Captures| {
            let number = |group: usize| found.get(group).and_then(|part| part.as_str().parse::<u32>().ok());
            let Some(limit) = found.get(1) else { return found[0].to_string() };
            let limit: Vec<_> = WORD
                .find_iter(limit.as_str())
                .map(|word| word.as_str())
                .filter(|word| !FILLER.contains(word))
                .collect();
            dates.push(When {
                limit: limit.join(" "),
                year: number(2).or(number(8)).or(number(9)).map(|year| year as i32),
                month: number(3).or_else(|| {
                    found.get(6)?.as_str()[..3].parse::<Month>().ok().map(|month| month.number_from_month())
                }),
                day: number(4).or(number(5)).or(number(7)),
            });
            " ".to_string()
        });
        let text = replaced(AMOUNT.replace_all(&text, amount).into_owned(), &COMPARISONS);
        let mut words: Vec<_> = WORD.find_iter(&text).map(|word| word.as_str().to_string()).collect();
        // Only the first one: "Will Will Smith …" is about Will Smith.
        if words.first().is_some_and(|word| word == "will") {
            words.remove(0);
        }
        words.retain(|word| !FILLER.contains(&word.as_str()));
        Self { words, dates }
    }

    /// With the years that dates leave out, and with one way to write the same limit. Next to a
    /// written year, as in "December 28 to January 3, 2027", nothing is guessed.
    fn dated(&self, year: impl Fn(u32, Option<u32>) -> Option<i32>) -> Self {
        let mut dated = self.clone();
        let guess = |date: &When| if date.year.is_none() { year(date.month?, date.day) } else { None };
        if let Some(years) = self.dates.iter().map(guess).collect::<Option<Vec<_>>>() {
            dated.dates.iter_mut().zip(years).for_each(|(date, year)| date.year = Some(year));
        }
        for date in &mut dated.dates {
            if let Some(last) = date.last_day() {
                let (year, month, day) = (Some(last.year()), Some(last.month()), Some(last.day()));
                *date = When { limit: "by".into(), year, month, day };
            }
        }
        dated
    }

    fn years(&self) -> BTreeSet<String> {
        self.dates.iter().filter_map(|date| date.year).map(|year| year.to_string()).collect()
    }

    fn landmarks(&self) -> BTreeSet<String> {
        let words = self.words.iter().filter(|word| is_landmark(word)).cloned();
        words.chain(self.dates.iter().map(|date| format!("{date:?}"))).collect()
    }

    /// The words to compare one by one, with a date as its month, day and year.
    fn terms(&self) -> BTreeSet<String> {
        let words = self.words.iter().filter(|word| !STOPWORDS.contains(&word.as_str())).cloned();
        words.chain(self.dates.iter().flat_map(When::parts)).collect()
    }

    /// "50+bps" and "50bps" are separate outcomes, so the plus sign stays.
    fn thresholds(&self) -> BTreeSet<&String> {
        self.words.iter().filter(|word| word.ends_with("bps")).collect()
    }
}

impl When {
    fn parts(&self) -> Vec<String> {
        let month = self.month.and_then(|month| Month::try_from(month as u8).ok());
        let month = month.map(|month| month.name().to_lowercase());
        let parts = [month, self.day.map(|day| format!("day {day}")), self.year.map(|year| year.to_string())];
        parts.into_iter().flatten().collect()
    }

    /// The last day of "by the end of June 2027", "before July 2027" or "before 2028".
    fn last_day(&self) -> Option<NaiveDate> {
        let (year, month) = (self.year?, self.month.unwrap_or(1));
        let first = NaiveDate::from_ymd_opt(year, month, self.day.unwrap_or(1))?;
        let next = match (self.limit.as_str(), self.month, self.day) {
            ("before", ..) => first,
            ("by end", Some(_), None) => first.checked_add_months(Months::new(1))?,
            ("by end", None, None) => first.checked_add_months(Months::new(12))?,
            _ => return None,
        };
        next.pred_opt()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Assessment {
    pub score: f64,
    pub reason_codes: Vec<&'static str>,
    pub auto_link: bool,
    pub confidence: &'static str,
}

fn normalized(text: &str) -> String {
    format!(" {} ", SEPARATORS.replace_all(&text.to_lowercase(), " ").trim())
}

fn jurisdictions(text: &str) -> BTreeSet<&'static str> {
    let text = normalized(text);
    JURISDICTIONS
        .iter()
        .filter(|(_, aliases)| aliases.iter().any(|alias| text.contains(&normalized(alias))))
        .map(|(key, _)| *key)
        .collect()
}

fn years(text: &str) -> BTreeSet<String> {
    YEAR.captures_iter(text).map(|found| found[1].to_string()).collect()
}

/// The words of a title with a capital letter, such as the names in it.
fn names(title: &str) -> BTreeSet<String> {
    let title = title.replace('.', "");
    let words = title.split(|letter: char| !letter.is_alphanumeric());
    words.filter(|word| word.contains(char::is_uppercase)).map(lowercase).collect()
}

pub fn assess(claim: &str, record: &MarketRecord) -> Assessment {
    let candidate = format!(
        "{} {} {}",
        record.title,
        record.description.as_deref().unwrap_or_default(),
        record.rules_text.as_deref().unwrap_or_default()
    );
    let full = Meaning::of(&candidate);
    // A title without a year means the one in which its market ends.
    let title = Meaning::of(&record.title).dated(|month, _| {
        let end = record.expiry_at?;
        [end - TimeDelta::days(1), end].iter().find(|end| end.month() == month).map(Datelike::year)
    });
    // In a claim "in January" is the next one, but the "week of December 28" can have begun.
    let now = py::now() - TimeDelta::days(7);
    let asked = Meaning::of(claim).dated(|month, day| {
        let is_over = (month, day.unwrap_or(31)) < (now.month(), now.day());
        (!title.years().is_empty()).then(|| now.year() + i32::from(is_over))
    });
    let is_same = asked == title;

    let (claim_terms, title_terms) = (asked.terms(), title.terms());
    let shared = |other: &BTreeSet<String>| claim_terms.intersection(other).count() as f64;
    let in_title = shared(&title_terms) / claim_terms.union(&title_terms).count().max(1) as f64;
    let in_text = shared(&(&full.terms() | &title_terms)) / claim_terms.len().max(1) as f64;
    let mut score = in_text * 0.65 + in_title * 0.35;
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

    let ours = asked.thresholds();
    // Fed rules explain rounding with example figures that are not this market's outcome.
    // Trust the title first. Use the rules only to catch a threshold that a differently
    // worded claim leaves out.
    let mut theirs = title.thresholds();
    if theirs.is_empty() && !is_same {
        theirs = full.thresholds();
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

    let (ours, theirs) = (asked.years(), &years(&candidate) | &title.years());
    if !ours.is_empty() && !theirs.is_empty() && ours.is_disjoint(&theirs) {
        reasons.push("deadline_year_mismatch");
        disqualified = true;
    } else if !ours.is_empty() && ours == theirs {
        reasons.push("deadline_year_match");
        score += 0.05;
    }

    let mut conflicts = 0;
    if !is_same {
        conflicts = asked.landmarks().symmetric_difference(&title.landmarks()).count();
        if conflicts > 0 {
            reasons.push("different_terms");
        }
        // More words can be the same person's first name. Other words are another person, and in
        // another order the names have other parts: "US invades Iran" and the reverse.
        let names = names(&record.title);
        let lacks = |words: &[String], word: &String| !words.contains(word);
        let is_other = asked.words.iter().any(|word| lacks(&title.words, word))
            && title.words.iter().any(|word| lacks(&asked.words, word) && names.contains(word));
        let shared = |words: &[String], others: &[String]| -> Vec<String> {
            words.iter().filter(|word| names.contains(*word) && others.contains(word)).cloned().collect()
        };
        if is_other || shared(&asked.words, &title.words) != shared(&title.words, &asked.words) {
            reasons.push("different_name");
            conflicts += 1;
        }
        disqualified |= conflicts > 0;
    }
    score = score.clamp(0.0, 1.0);
    let (confidence, auto_link) = if disqualified {
        // Keep plausible alternatives available for manual selection, but never rank a
        // conflicting threshold or date above an eligible exact title.
        score = (score.min(0.69) - 0.04 * (conflicts.max(1) - 1) as f64).max(0.0);
        ("low", false)
    } else if is_same && score >= 0.78 {
        ("high", true)
    } else {
        // Similar words can still ask something else.
        score *= 0.9;
        if score >= 0.50 {
            reasons.push("confirmation_required");
            ("medium", false)
        } else {
            ("low", false)
        }
    };
    if reasons.is_empty() {
        reasons.push("lexical_similarity_only");
    }
    Assessment { score: py::round(score, 4), reason_codes: reasons, auto_link, confidence }
}

/// The words of a claim that a search needs: "ceasefire russia ukraine march 31 2027".
pub fn keywords(claim: &str) -> String {
    let asked = Meaning::of(claim);
    let words = asked.words.iter().filter(|word| !STOPWORDS.contains(&word.as_str()));
    let words = words.map(|word| word.replace('_', ".").replace("bps", " bps"));
    let dates = asked.dates.iter().flat_map(When::parts).map(|part| part.replace("day ", ""));
    words.chain(dates).collect::<Vec<_>>().join(" ")
}

/// Puts the markets with the most words and numbers of a search first. Others keep their order.
pub fn sort_by_words(query: &str, records: &mut [MarketRecord]) {
    let asked = Meaning::of(query);
    let terms = asked.terms();
    let missing = |record: &MarketRecord| {
        let text = format!("{} {}", record.title, record.event_title.as_deref().unwrap_or_default());
        terms.difference(&Meaning::of(&text).terms()).count()
    };
    let has_month = asked.dates.iter().any(|date| date.month.is_some());
    if has_month || asked.words.iter().any(|word| is_landmark(word)) {
        records.sort_by_cached_key(missing);
    } else {
        // The feed knows that "Super Bowl" is about the NFL championship, which no title says. So
        // without a number, a month or a direction its order of events stays.
        let events = records.chunk_by_mut(|a, b| a.event_slug == b.event_slug);
        events.for_each(|event| event.sort_by_cached_key(missing));
    }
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
