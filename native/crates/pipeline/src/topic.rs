//! Which side of the question a statement supports, judged by its words alone.

use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use ib_core::enums::{ClaimFamily, Stance};
use ib_core::py;
use ib_core::rows::{FactClaim, RuleParse, Source};
use regex::Regex;
use serde_json::Value;

use crate::cues;
use crate::facts::is_from_search;
use crate::questions::{is_political, news_subject};
use crate::text::{Terms, count, expand, expand_lower, has_any, has_phrase, pattern, shared, terms};

/// The question of a run, prepared for comparison with many texts.
pub struct Topic<'a> {
    pub rules: &'a RuleParse,
    pub question: Terms,
    pub yes: Terms,
    pub no: Terms,
    pub entities: Vec<String>,
    pub action: String,
    /// What a news report would call the event, for the web search.
    pub query: String,
    /// From when on an event counts. `None` when earlier ones count as well.
    starts: Option<DateTime<Utc>>,
    /// The question and its YES condition in lower case.
    context: String,
}

pub fn strings(list: &Value) -> impl Iterator<Item = &str> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str)
}

fn compare<T: PartialOrd>(yes: T, no: T) -> Stance {
    if yes > no {
        Stance::Yes
    } else if no > yes {
        Stance::No
    } else {
        Stance::Neutral
    }
}

impl<'a> Topic<'a> {
    pub fn new(rules: &'a RuleParse) -> Self {
        Self {
            question: terms(&expand(&rules.question_text)),
            yes: terms(&expand(&rules.yes_condition)),
            no: terms(&expand(&rules.no_condition)),
            entities: strings(&rules.entity_names).map(expand_lower).collect(),
            action: rules.action.to_lowercase(),
            query: news_subject(&rules.question_text),
            starts: rules.deadline_provenance["starts_utc"].as_str().and_then(py::parse_time),
            context: format!("{} {}", rules.question_text, rules.yes_condition).to_lowercase(),
            rules,
        }
    }

    /// Whether a fact is from before the period of the question. A page cannot report what happened
    /// after its own date. The date from a search does not show that: an encyclopedia has the day on
    /// which its entry began.
    pub fn is_too_early(&self, source: &Source, fact: &FactClaim) -> bool {
        let latest = fact.event_date.or_else(|| source.published_at.filter(|_| !is_from_search(source)));
        latest.zip(self.starts).is_some_and(|(day, start)| day.date_naive() < start.date_naive())
    }

    /// Today and the period of the question, for the prompts.
    pub fn dates(&self) -> [String; 3] {
        let day = |time: DateTime<Utc>| time.date_naive().to_string();
        let deadline = self.rules.deadline_utc.map(day).or_else(|| self.rules.deadline_text.clone());
        [
            format!("today_utc: {}", day(py::now())),
            format!("events_count_from: {}", self.starts.map_or("no limit".into(), day)),
            format!("deadline_utc: {}", deadline.as_deref().unwrap_or("unknown")),
        ]
    }

    pub fn stance(&self, text: &str) -> Stance {
        if let Some(stance) = self.political_stance(text) {
            return stance;
        }
        let family = self.rules.claim_family;
        if family == ClaimFamily::LegalCase {
            return self.merits_stance(&text.to_lowercase()).unwrap_or(Stance::Neutral);
        }
        let lowered = expand_lower(text);
        if family == ClaimFamily::GenericManual {
            return self.generic_stance(&lowered);
        }
        let words = terms(&lowered);
        let (easing, tightening) = self.macro_scores(&lowered);
        let mut yes = shared(&words, &self.yes) + easing;
        let mut no = shared(&words, &self.no) + tightening;
        if yes == 0 && no == 0 {
            yes = has_any(&lowered, cues::POSITIVE).into();
            no = has_any(&lowered, cues::NEGATIVE).into();
        }
        compare(yes, no)
    }

    fn political_stance(&self, text: &str) -> Option<Stance> {
        if !is_political(&self.context) {
            return None;
        }
        let lowered = expand_lower(text);
        let asks_about_republicans = has_any(&self.context, &["republican", "gop"]);
        if !asks_about_republicans && !self.context.contains("democrat") {
            if self.context.contains("impeach") && lowered.contains("impeach") {
                if has_any(&lowered, cues::FORECAST_NEGATIVE) {
                    return Some(Stance::No);
                }
                if has_any(&lowered, cues::FORECAST_POSITIVE) {
                    return Some(Stance::Yes);
                }
            }
            return None;
        }
        let (ours, theirs) =
            if asks_about_republicans { (&*REPUBLICANS, &*DEMOCRATS) } else { (&*DEMOCRATS, &*REPUBLICANS) };
        let (we_win, we_lose) = (ours.positive.is_match(&lowered), ours.negative.is_match(&lowered));
        let (they_win, they_lose) = (theirs.positive.is_match(&lowered), theirs.negative.is_match(&lowered));
        if we_win && !they_win && !we_lose {
            Some(Stance::Yes)
        } else if we_lose && !they_lose || they_win && !we_win && !they_lose {
            Some(Stance::No)
        } else if they_lose && !we_lose {
            Some(Stance::Yes)
        } else {
            None
        }
    }

    fn generic_stance(&self, lowered: &str) -> Stance {
        let names_topic = has_any(lowered, cues::CONFLICT_CONTEXT)
            || self.entities.iter().any(|entity| lowered.contains(entity));
        if !names_topic {
            return Stance::Neutral;
        }
        if matches!(self.action.as_str(), "restart" | "resume" | "reignite") {
            return compare(count(lowered, cues::RESTART_YES), count(lowered, cues::RESTART_NO));
        }
        if let Some(stance) = self.appointment_stance(lowered) {
            return stance;
        }
        let words = terms(lowered);
        let only = |ours: &Terms, theirs: &Terms| {
            let is_filler = |term: &str| matches!(term, "happen" | "happens" | "true" | "not" | "false");
            words
                .iter()
                .filter(|term| ours.contains(*term) && !theirs.contains(*term) && !is_filler(term))
                .count()
        };
        let names_action =
            !self.action.is_empty() && self.action != "resolve" && lowered.contains(&self.action);
        let yes = only(&self.yes, &self.no)
            + usize::from(names_action)
            + usize::from(has_any(lowered, cues::POSITIVE));
        let no = only(&self.no, &self.yes) + usize::from(has_any(lowered, cues::NEGATIVE));
        compare(yes, no)
    }

    pub fn asks_about_appointment(&self) -> bool {
        has_any(&self.context, cues::APPOINTMENT_QUESTION)
    }

    /// `None` when the question is not about an appointment, or the text gives no sign.
    pub fn appointment_stance(&self, lowered: &str) -> Option<Stance> {
        if !self.asks_about_appointment() {
            return None;
        }
        let mut names = self.entities.iter().filter(|name| !name.is_empty()).peekable();
        if names.peek().is_some() && !names.any(|name| lowered.contains(name)) {
            return Some(Stance::Neutral);
        }
        let stance = compare(count(lowered, cues::APPOINTMENT_YES), count(lowered, cues::APPOINTMENT_NO));
        (stance != Stance::Neutral).then_some(stance)
    }

    /// Signs that a rate cut becomes more likely, and less likely. Swapped for a question about a hike.
    fn macro_scores(&self, lowered: &str) -> (usize, usize) {
        if self.rules.claim_family != ClaimFamily::MacroPolicy {
            return (0, 0);
        }
        let (yes, no) = easing_scores(lowered);
        if has_any(&self.action, &["cut", "ease"]) {
            (yes, no)
        } else if has_any(&self.action, &["hike", "raise"]) {
            (no, yes)
        } else {
            (0, 0)
        }
    }

    /// Whether YES means that the court stops the challenged action.
    fn yes_blocks_action(&self) -> bool {
        has_any(
            &self.rules.yes_condition.to_lowercase(),
            &["strike down", "block", "invalidate", "rule against", "unconstitutional"],
        )
    }

    pub fn injunction_favors_yes(&self) -> bool {
        self.yes_blocks_action()
            || has_any(
                &self.rules.yes_condition.to_lowercase(),
                &[
                    "wins meaningful court relief",
                    "wins the lawsuit",
                    "prevailing on the merits",
                    "obtaining the injunction",
                ],
            )
    }

    pub fn merits_stance(&self, lowered: &str) -> Option<Stance> {
        let (against, in_favor) =
            if self.yes_blocks_action() { (Stance::Yes, Stance::No) } else { (Stance::No, Stance::Yes) };
        if has_phrase(lowered, cues::MERITS_AGAINST) {
            Some(against)
        } else if has_phrase(lowered, cues::MERITS_FOR) {
            Some(in_favor)
        } else {
            None
        }
    }
}

fn easing_scores(lowered: &str) -> (usize, usize) {
    let mut yes = 2 * count(lowered, cues::EASING_YES);
    let mut no = 2 * count(lowered, cues::EASING_NO);
    let mut add = |topic: &[&str], easing: &[&str], tightening: &[&str]| {
        if has_any(lowered, topic) {
            yes += usize::from(has_any(lowered, easing));
            no += usize::from(has_any(lowered, tightening));
        }
    };
    add(&["inflation", "pce", "cpi", "price index"], cues::INFLATION_COOLING, cues::INFLATION_HOT);
    add(
        &["gdp", "growth", "economy", "economic activity"],
        &["slow", "slowed", "slowing", "weak", "weaker", "contract", "contraction"],
        &["accelerate", "accelerated", "accelerating", "increase", "increased", "strong", "resilient"],
    );
    add(
        &["jobs", "jobless claims", "labor market", "payroll", "unemployment"],
        &["soft", "softened", "softening", "weak", "weaker", "rise", "rising", "rose", "higher"],
        &["strong", "solid", "resilient", "hot"],
    );
    (yes, no)
}

/// Finds a party near a word such as "favored", in the same part of a sentence.
struct Party {
    positive: Regex,
    negative: Regex,
}

static REPUBLICANS: LazyLock<Party> = LazyLock::new(|| Party::new("republican|republicans|gop"));
static DEMOCRATS: LazyLock<Party> = LazyLock::new(|| Party::new("democrat|democrats|democratic"));

impl Party {
    fn new(names: &str) -> Self {
        let near = |cues: &[&str]| {
            let cues = cues.join("|");
            Regex::new(&format!(
                r"\b(?:{names})\b[^.!?;,]{{0,90}}\b(?:{cues})\b|\b(?:{cues})\b[^.!?;,]{{0,45}}\b(?:{names})\b"
            ))
            .expect("a valid pattern")
        };
        Self { positive: near(cues::FORECAST_POSITIVE), negative: near(cues::FORECAST_NEGATIVE) }
    }
}

/// The court decided something, but not the question itself.
pub fn defers_merits(lowered: &str) -> bool {
    pattern!(DEFERRAL, r"did not[^.]{0,80}(?:weigh in on|(?:decide|address|rule on) whether)");
    has_any(lowered, cues::MERITS_DEFERRAL) || DEFERRAL.is_match(lowered)
}

/// The ruling concerns only how far an injunction reaches.
pub fn concerns_scope_only(lowered: &str) -> bool {
    lowered.contains("injunction")
        && injunction_granted(lowered).is_none()
        && has_any(lowered, cues::INJUNCTION_SCOPE)
}

pub fn injunction_granted(lowered: &str) -> Option<bool> {
    if !lowered.contains("injunction") {
        None
    } else if has_any(lowered, &["granted", "won", "secured", "obtained"]) {
        Some(true)
    } else if has_any(lowered, &["denied", "refused", "declined", "lost"]) {
        Some(false)
    } else {
        None
    }
}
