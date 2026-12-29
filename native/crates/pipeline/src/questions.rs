//! What a question asks: its kind, the parties and the conditions for YES and NO.

use ib_core::drafts::ScoringPolicy;
use ib_core::enums::{ClaimFamily, EvidenceRole, TemplateKey};
use ib_core::py;

use crate::cues;
use crate::text::{MONTHS, has_any, pattern, squash};

pub fn detect_template(text: &str) -> TemplateKey {
    let lowered = text.to_lowercase();
    let mentions = |words: &[&str]| has_any(&lowered, words);
    if mentions(&[
        "scotus",
        "supreme court",
        "injunction",
        "judge",
        "court",
        "constitutionality",
        "constitutional",
        "strike down",
        "uphold",
        "merits",
        "oral arguments",
        "oral argument",
        "lawsuit",
    ]) {
        TemplateKey::LegalCase
    } else if mentions(&["fed", "fomc", "rate cut", "inflation", "jobs report"]) {
        TemplateKey::MacroPolicy
    } else if is_political(text) {
        TemplateKey::NarrativeManual
    } else if mentions(&["approve", "approval", "announce", "filing", "file", "ruling", "official", "by "]) {
        TemplateKey::OfficialEvent
    } else if mentions(&["sentiment", "narrative", "consensus", "buzz", "vibe"]) {
        TemplateKey::NarrativeManual
    } else {
        TemplateKey::GenericManual
    }
}

pub fn is_political(text: &str) -> bool {
    has_any(&text.to_lowercase(), cues::POLITICS)
}

/// The question without "Will" and its deadline, for a search when no model wrote better words.
pub fn news_subject(question: &str) -> String {
    pattern!(
        DEADLINE,
        &format!(
            r"(?i)\s+(?:at|by|before|through|until|in|on|after|during)\s+(?:(?:the\s+)?end\s+of\s+)?(?:(?:{MONTHS}|q[1-4])\b(?:\s+\d{{1,2}}\b)?(?:,?\s+20\d{{2}}\b)?|20\d{{2}}(?:-\d{{2}}-\d{{2}})?\b)"
        )
    );
    // Polymarket writes "US x Iran" for two sides.
    let subject = DEADLINE.replace_all(question.trim_end_matches('?'), "").replace(" x ", " ");
    let is_question_word = |word: &&str| cues::QUESTION_WORDS.contains(&word.to_lowercase().as_str());
    py::words(&subject).skip_while(is_question_word).collect::<Vec<_>>().join(" ")
}

pub fn looks_binary(text: &str) -> bool {
    let lowered = text.to_lowercase();
    ["will ", "is ", "does "].iter().any(|start| lowered.starts_with(start))
}

pub fn official_domains(template: TemplateKey) -> &'static [&'static str] {
    match template {
        TemplateKey::MacroPolicy => &["federalreserve.gov", "bls.gov", "bea.gov", "fred.stlouisfed.org"],
        TemplateKey::LegalCase => &["supremecourt.gov", "uscourts.gov", "justice.gov"],
        TemplateKey::OfficialEvent => &["sec.gov", "federalreserve.gov", "whitehouse.gov", "justice.gov"],
        TemplateKey::NarrativeManual | TemplateKey::GenericManual => &[],
    }
}

/// Who sues whom, for a question such as "Will A win its lawsuit against B?".
pub fn legal_parties(text: &str) -> Option<(String, String)> {
    pattern!(
        LAWSUIT,
        r"(?i)^\s*will\s+(.+?)\s+win\s+(?:its|his|her|their)?\s*lawsuit\s+against\s+(.+?)\s*\??\n?$"
    );
    let found = LAWSUIT.captures(text)?;
    let (plaintiff, defendant) = (legal_party(&found[1]), legal_party(&found[2]));
    (!plaintiff.is_empty() && !defendant.is_empty()).then_some((plaintiff, defendant))
}

fn legal_party(name: &str) -> String {
    pattern!(ARTICLE, r"(?i)^the\s+");
    let name = py::strip(name).trim_end_matches('?');
    let name = ARTICLE.replace(name, "");
    match name.to_lowercase().as_str() {
        "dod" | "pentagon" => "Department of Defense".into(),
        "scotus" => "Supreme Court".into(),
        _ => name.into_owned(),
    }
}

/// The side in "Will the court side with X?".
fn legal_side(text: &str) -> Option<String> {
    pattern!(
        SIDE,
        r"(?i)^\s*will\s+(?:the\s+)?(?:supreme court|scotus|court|judge)\s+side with\s+(.+?)\s*\??\n?$"
    );
    pattern!(ORDER, r"(?i)\beo\b");
    let found = SIDE.captures(text)?;
    let side = squash(&ORDER.replace_all(&found[1], "executive order"));
    Some(side.trim_end_matches('?').to_string()).filter(|side| !side.is_empty())
}

pub fn conditions(text: &str, family: ClaimFamily) -> (String, String) {
    let claim = text.trim_end_matches('?');
    let lowered = text.to_lowercase();
    let lowered = py::strip(&lowered);
    if family == ClaimFamily::LegalCase {
        legal_conditions(text, claim, lowered)
    } else if lowered.starts_with("will ") {
        let event = tail(claim, 5);
        (format!("YES if {event} happens."), format!("NO if {event} does not happen."))
    } else if lowered.starts_with("is ") {
        let state = tail(claim, 3);
        (format!("YES if {state} is true."), format!("NO if {state} is false."))
    } else {
        (
            format!("YES if the proposition '{claim}' is true."),
            format!("NO if the opposite of '{claim}' is true."),
        )
    }
}

/// Everything after the first `count` characters.
fn tail(text: &str, count: usize) -> &str {
    &text[py::first(text, count).len()..]
}

fn legal_conditions(text: &str, claim: &str, lowered: &str) -> (String, String) {
    if let Some((plaintiff, defendant)) = legal_parties(text) {
        return (
            format!(
                "YES if {plaintiff} wins meaningful court relief against {defendant}, such as prevailing on the merits or obtaining the injunction or order the suit seeks."
            ),
            format!(
                "NO if {plaintiff} loses against {defendant}, the case is dismissed, or the court denies relief and lets {defendant}'s position stand."
            ),
        );
    }
    if let Some(side) = legal_side(text) {
        const ACTIONS: &[&str] =
            &["executive order", "order", "rule", "policy", "statute", "law", "regulation", "ban", "program"];
        if has_any(&side.to_lowercase(), ACTIONS) {
            return (
                format!("YES if the court upholds, allows, or lets {side} take effect on the merits."),
                format!(
                    "NO if the court blocks, strikes down, invalidates, or rules against {side} on the merits."
                ),
            );
        }
        return (
            format!(
                "YES if the court sides with {side} on the merits and grants the relief or position that side seeks."
            ),
            format!(
                "NO if the court rules against {side} on the merits or denies the relief that side seeks."
            ),
        );
    }
    if lowered.contains("strike down") {
        (
            format!(
                "YES if {claim} is true and the court invalidates or rules against the challenged action."
            ),
            "NO if the court upholds, allows, or refuses to strike down the challenged action.".into(),
        )
    } else if lowered.contains("uphold") {
        (
            format!("YES if {claim} is true and the court upholds or allows the challenged action."),
            "NO if the court blocks, invalidates, or strikes down the challenged action.".into(),
        )
    } else {
        (
            format!("YES if the court outcome described in '{claim}' happens on the merits."),
            "NO if the opposite court outcome happens on the merits.".into(),
        )
    }
}

pub fn scoring_policy(family: ClaimFamily) -> ScoringPolicy {
    let mut allowed_roles =
        vec![EvidenceRole::Outcome, EvidenceRole::DirectSupport, EvidenceRole::DirectContradiction];
    let commentary_mode = match family {
        ClaimFamily::OfficialEvent | ClaimFamily::GenericManual => "none",
        ClaimFamily::MacroPolicy | ClaimFamily::LegalCase => "expert_only",
        ClaimFamily::NarrativeManual => "bounded",
    };
    if commentary_mode != "none" {
        allowed_roles.push(EvidenceRole::Commentary);
    }
    ScoringPolicy {
        allowed_roles,
        commentary_mode: commentary_mode.into(),
        procedural_mode: "uncertainty_only".into(),
    }
}

/// Up to five capitalized names.
pub fn entity_names(text: &str) -> Vec<String> {
    pattern!(NAME, r"\b[A-Z][a-zA-Z]{2,}(?:\s+[A-Z][a-zA-Z]{2,})*\b");
    let mut names = Vec::new();
    for found in NAME.find_iter(text) {
        let words = py::words(found.as_str())
            .skip_while(|word| cues::QUESTION_WORDS.contains(&word.to_lowercase().as_str()));
        let name = words.collect::<Vec<_>>().join(" ");
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names.truncate(5);
    names
}

pub fn detect_action(text: &str) -> &'static str {
    const ACTIONS: &[&str] = &[
        "approve",
        "announce",
        "file",
        "rule",
        "restart",
        "resume",
        "cut",
        "win",
        "side with",
        "launch",
        "strike down",
        "uphold",
        "block",
        "invalidate",
    ];
    let lowered = text.to_lowercase();
    ACTIONS.iter().find(|action| lowered.contains(*action)).copied().unwrap_or("resolve")
}
