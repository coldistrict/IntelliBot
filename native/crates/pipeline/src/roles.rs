//! What part a verified fact plays: proof, procedure, timing, comment or background.
//! Fixed rules correct the model's choice, because the role decides what may be scored.

use ib_core::drafts::EvidenceRoleDraft;
use ib_core::enums::{ClaimFamily, ClaimType, EvidenceRole, SourceKind, SourceTier, Stance};
use ib_core::ports::ModelCall;
use ib_core::py;
use ib_core::rows::{FactClaim, Source};
use ib_core::{Result, scoring};

use crate::Run;
use crate::cues;
use crate::facts::{event_day, published};
use crate::text::{has_any, has_phrase, pattern};
use crate::topic::{Topic, concerns_scope_only, defers_merits, injunction_granted};

impl Run<'_> {
    pub fn classify_role(&self, topic: &Topic, source: &Source, fact: &FactClaim) -> Result<EvidenceRole> {
        let rules = topic.rules;
        let mut context = vec![
            format!("question: {}", rules.question_text),
            format!("claim_family: {}", rules.claim_family),
            format!("yes_condition: {}", rules.yes_condition),
            format!("no_condition: {}", rules.no_condition),
        ];
        context.extend(topic.dates());
        context.extend([
            format!("source_kind: {}", source.source_kind),
            format!("source_tier: {}", source.source_tier),
            published(source),
            format!("fact: {}", fact.normalized_fact),
            format!("quote: {}", fact.exact_quote),
            format!("event_date: {}", event_day(fact)),
            format!("verification: {}", fact.verifier_status),
        ]);
        let prompt = crate::fill(include_str!("../prompts/evidence_role_v2.txt"), &context);
        let call = ModelCall::new::<EvidenceRoleDraft>(
            "evidence_role",
            "evidence_role_v2",
            "Return JSON only.",
            &prompt,
        );
        let answer: Option<EvidenceRoleDraft> =
            self.ask(&*self.processor.openai, &call, py::len(&source.excerpt) > 80)?;
        let proposed = answer.map_or_else(|| fallback_role(topic, source, fact), |draft| draft.evidence_role);
        Ok(corrected_role(topic, source, fact, proposed))
    }
}

/// Roles that follow from where the fact came from.
fn role_from_source(source: &Source, fact: &FactClaim) -> Option<EvidenceRole> {
    if fact.claim_type == ClaimType::RuleNote || source.source_kind == SourceKind::ManualInput {
        Some(EvidenceRole::Background)
    } else if scoring::is_social(source)
        && matches!(source.source_tier, SourceTier::GenericSocial | SourceTier::ReporterSocial)
    {
        Some(EvidenceRole::Sentiment)
    } else {
        None
    }
}

fn timing_or_procedural(text: &str) -> Option<EvidenceRole> {
    if has_any(text, cues::TIMING) {
        Some(EvidenceRole::Timing)
    } else if has_any(text, cues::PROCEDURAL) {
        Some(EvidenceRole::Procedural)
    } else {
        None
    }
}

fn is_opinion(fact: &FactClaim) -> bool {
    matches!(fact.claim_type, ClaimType::Opinion | ClaimType::Forecast)
}

/// Whether the role is for proof, which settles the question or a part of it.
pub fn is_directional(role: EvidenceRole) -> bool {
    matches!(role, EvidenceRole::Outcome | EvidenceRole::DirectSupport | EvidenceRole::DirectContradiction)
}

pub fn direct_role(stance: Stance) -> Option<EvidenceRole> {
    match stance {
        Stance::Yes => Some(EvidenceRole::DirectSupport),
        Stance::No => Some(EvidenceRole::DirectContradiction),
        Stance::Neutral => None,
    }
}

/// The role by fixed rules, for when no model answers.
pub fn fallback_role(topic: &Topic, source: &Source, fact: &FactClaim) -> EvidenceRole {
    let text = fact.normalized_fact.to_lowercase();
    if let Some(role) = role_from_source(source, fact) {
        return role;
    }
    if topic.rules.claim_family == ClaimFamily::LegalCase {
        return legal_role(topic, fact, &text);
    }
    if has_any(&text, cues::TIMING) {
        return EvidenceRole::Timing;
    }
    if let Some(role) = direct_role(topic.stance(&fact.normalized_fact)) {
        role
    } else if is_opinion(fact) {
        EvidenceRole::Commentary
    } else if has_any(&text, cues::PROCEDURAL) {
        EvidenceRole::Procedural
    } else {
        EvidenceRole::Background
    }
}

fn legal_role(topic: &Topic, fact: &FactClaim, text: &str) -> EvidenceRole {
    if defers_merits(text) || concerns_scope_only(text) {
        return EvidenceRole::Procedural;
    }
    let injunction = injunction_granted(text);
    let decided = injunction.is_some() || has_phrase(text, cues::LEGAL_DECISION);
    if !decided && has_any(text, cues::LEGAL_BACKGROUND) {
        return EvidenceRole::Background;
    }
    let stance = match injunction {
        Some(granted) if granted == topic.injunction_favors_yes() => Some(Stance::Yes),
        Some(_) => Some(Stance::No),
        None => topic.merits_stance(text),
    };
    if let Some(role) = stance.and_then(direct_role) {
        role
    } else if has_any(text, cues::PROCEDURAL) {
        EvidenceRole::Procedural
    } else if has_any(text, cues::TIMING) {
        EvidenceRole::Timing
    } else if is_opinion(fact) {
        EvidenceRole::Commentary
    } else {
        EvidenceRole::Background
    }
}

/// The proposed role after the fixed rules had their say.
pub fn corrected_role(
    topic: &Topic,
    source: &Source,
    fact: &FactClaim,
    proposed: EvidenceRole,
) -> EvidenceRole {
    if let Some(role) = role_from_source(source, fact) {
        return role;
    }
    let text = fact.normalized_fact.to_lowercase();
    match topic.rules.claim_family {
        ClaimFamily::LegalCase => corrected_legal_role(topic, fact, &text, proposed),
        ClaimFamily::GenericManual => corrected_generic_role(topic, fact, &text, proposed),
        _ => timing_or_procedural(&text).unwrap_or(proposed),
    }
}

fn corrected_legal_role(topic: &Topic, fact: &FactClaim, text: &str, proposed: EvidenceRole) -> EvidenceRole {
    if defers_merits(text) || concerns_scope_only(text) {
        return EvidenceRole::Procedural;
    }
    let decided = injunction_granted(text).is_some() || has_phrase(text, cues::LEGAL_DECISION);
    if decided {
        if is_opinion(fact) || has_phrase(text, cues::LEGAL_COMMENTARY) {
            return EvidenceRole::Commentary;
        }
        let overlooked =
            matches!(proposed, EvidenceRole::Background | EvidenceRole::Timing | EvidenceRole::Procedural);
        return if overlooked { legal_role(topic, fact, text) } else { proposed };
    }
    if has_any(text, cues::LEGAL_BACKGROUND) {
        return EvidenceRole::Background;
    }
    timing_or_procedural(text)
        .unwrap_or_else(|| if is_directional(proposed) { legal_role(topic, fact, text) } else { proposed })
}

fn corrected_generic_role(
    topic: &Topic,
    fact: &FactClaim,
    text: &str,
    proposed: EvidenceRole,
) -> EvidenceRole {
    if let Some(role) = timing_or_procedural(text) {
        return role;
    }
    let stance = topic.stance(&fact.normalized_fact);
    let speculative = has_any(text, cues::SPECULATIVE) && topic.appointment_stance(text).is_none();
    if !is_directional(proposed) {
        return match direct_role(stance) {
            Some(role) if proposed == EvidenceRole::Background && !speculative => role,
            _ => proposed,
        };
    }
    if stance == Stance::Neutral || speculative {
        return if is_opinion(fact) { EvidenceRole::Commentary } else { EvidenceRole::Background };
    }
    let conflicts = match proposed {
        EvidenceRole::DirectSupport => stance != Stance::Yes,
        EvidenceRole::DirectContradiction => stance != Stance::No,
        _ => false,
    };
    if conflicts { EvidenceRole::Background } else { proposed }
}

/// The role of a fact that never counts, whatever the model judges think of it.
pub fn context_role(topic: &Topic, source: &Source, fact: &FactClaim) -> Option<EvidenceRole> {
    let text = fact.normalized_fact.to_lowercase();
    let is_legal = topic.rules.claim_family == ClaimFamily::LegalCase;
    role_from_source(source, fact)
        .or_else(|| is_appointment_history(topic, &text).then_some(EvidenceRole::Background))
        .or_else(|| timing_or_procedural(&text).filter(|_| is_legal))
}

/// The role that the model judges agreed on. A plan, a formal step or an event from before the period
/// of the question is no proof. It can still make one side more likely.
pub fn guarded_role(
    topic: &Topic,
    source: &Source,
    fact: &FactClaim,
    proposed: EvidenceRole,
) -> EvidenceRole {
    let is_open = || {
        timing_or_procedural(&fact.normalized_fact.to_lowercase()).is_some()
            || topic.is_too_early(source, fact)
    };
    if is_directional(proposed) && is_open() { EvidenceRole::Background } else { proposed }
}

/// An earlier job of the same person says little about the appointment in question.
fn is_appointment_history(topic: &Topic, text: &str) -> bool {
    pattern!(YEAR, r"\b(?:19|20)\d{2}\b");
    const PAST: &[&str] = &[
        "former",
        "previous",
        "previously",
        "left",
        "managed",
        "was appointed",
        "was unveiled",
        "took over",
        "tenure",
    ];
    const CURRENT: &[&str] = &[
        "current",
        "currently",
        "direct contact",
        "held discussions",
        "negotiations",
        "preferred choice",
        "return",
        "set to",
        "talks",
        "top choice",
    ];
    topic.asks_about_appointment() && (YEAR.is_match(text) || has_any(text, PAST)) && !has_any(text, CURRENT)
}
