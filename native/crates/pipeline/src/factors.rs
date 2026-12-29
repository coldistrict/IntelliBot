//! Turns each verified fact into a factor: a direction, a strength and a weight.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use ib_core::drafts::{EvidenceAdjudicationDraft, FactorMappingDraft};
use ib_core::enums::*;
use ib_core::ports::{ModelCall, ModelClient};
use ib_core::rows::{AnalysisRequest, AnalysisRun, FactClaim, Factor, Source};
use ib_core::{Error, Result, parallel, progress, py, scoring};

use crate::Run;
use crate::cues;
use crate::roles::guarded_role;
use crate::topic::{Topic, strings};

const MIN_RELEVANCE: f64 = 0.35;
const MIN_RELIABILITY: f64 = 0.35;
const MIN_DIRECTION: f64 = 0.20;

impl Run<'_> {
    pub fn map_factors(
        &self,
        request: &mut AnalysisRequest,
        topic: &Topic,
        run: &AnalysisRun,
        facts: &[(FactClaim, &Source)],
    ) -> Result<Vec<Factor>> {
        progress::running(
            request,
            "factor_mapping",
            "Mapping verified claims into directional factors and weight multipliers.",
        );
        self.save(request)?;

        let mappings = parallel::map(facts, |(fact, source)| {
            let judgments = self.judge(topic, source, fact)?;
            Ok(if judgments.is_empty() {
                fixed_mapping(topic, source, fact)
            } else {
                combine(topic, source, fact, &judgments)
            })
        })?;

        let mut seen: HashMap<&str, usize> = HashMap::new();
        let mut factors = Vec::new();
        for ((fact, source), mapping) in facts.iter().zip(mappings) {
            let group = fact.uniqueness_group.as_deref().unwrap_or_default();
            let repeats = seen.entry(group).or_default();
            let now = py::now();
            let mut factor = Factor {
                id: 0,
                analysis_run_id: run.id,
                fact_claim_id: fact.id,
                stance: mapping.stance,
                strength: mapping.strength,
                evidence_role: mapping.evidence_role,
                used_in_scoring: mapping.used_in_scoring,
                exclusion_reason: mapping.exclusion_reason,
                source_weight: scoring::source_weight(source.source_tier),
                freshness_multiplier: freshness(source, now),
                uniqueness_multiplier: if group.is_empty() || *repeats == 0 { 1.0 } else { 0.25 },
                template_multiplier: scoring::template_multiplier(topic.rules.template_detected),
                final_weight: 0.0,
                rationale: mapping.rationale,
                created_at: now,
            };
            *repeats += 1;
            if factor.used_in_scoring {
                factor.final_weight = weight(fact, &factor);
            }
            factors.push(factor);
        }
        progress::complete(
            request,
            "factor_mapping",
            &format!("Generated {} weighted factor(s) for the probability model.", factors.len()),
        );
        self.db.with(|s| {
            for factor in &mut factors {
                factor.insert(s)?;
            }
            request.update(s, progress::CHANGED)?;
            s.commit()
        })?;
        Ok(factors)
    }

    /// Ask both models for their view. One that fails is left out.
    fn judge(
        &self,
        topic: &Topic,
        source: &Source,
        fact: &FactClaim,
    ) -> Result<Vec<EvidenceAdjudicationDraft>> {
        let clients: [&dyn ModelClient; 2] = [&*self.processor.openai, &*self.processor.xai];
        let rules = topic.rules;
        let context = [
            format!("question: {}", rules.question_text),
            format!("claim_family: {}", rules.claim_family),
            format!("yes_condition: {}", rules.yes_condition),
            format!("no_condition: {}", rules.no_condition),
            format!("directional_scoring_policy: {}", py::repr(&rules.directional_scoring_policy)),
            format!("source_title: {}", source.title.as_deref().unwrap_or_default()),
            format!("source_kind: {}", source.source_kind),
            format!("source_tier: {}", source.source_tier),
            format!("source_domain: {}", source.domain.as_deref().unwrap_or_default()),
            format!("source_excerpt: {}", source.excerpt),
            format!("fact: {}", fact.normalized_fact),
            format!("quote: {}", fact.exact_quote),
            format!("claim_type: {}", fact.claim_type),
            format!("directness: {}", fact.directness),
            format!("verification: {}", fact.verifier_status),
            format!("verification_notes: {}", fact.verifier_notes.as_deref().unwrap_or_default()),
            format!("current_evidence_role: {}", fact.evidence_role),
        ];
        let prompt = crate::fill(include_str!("../prompts/evidence_adjudication_v1.txt"), &context);
        let call = ModelCall::new::<EvidenceAdjudicationDraft>(
            "evidence_adjudication",
            "evidence_adjudication_v1",
            "Return conservative structured JSON only.",
            &prompt,
        );
        let mut judgments = Vec::new();
        for client in clients.into_iter().filter(|client| client.is_configured()) {
            match call.ask(client, &self.db, &self.ctx) {
                Ok(judgment) => judgments.push(judgment),
                Err(error @ Error::Budget(_)) => return Err(error),
                Err(error) => crate::log_failure(client, call.task_name, &error),
            }
        }
        Ok(judgments)
    }
}

pub fn combine(
    topic: &Topic,
    source: &Source,
    fact: &FactClaim,
    judgments: &[EvidenceAdjudicationDraft],
) -> FactorMappingDraft {
    let average = |score: fn(&EvidenceAdjudicationDraft) -> f64| {
        py::sum(judgments.iter().map(score)) / judgments.len() as f64
    };
    let relevance = average(|judgment| judgment.relevance_score);
    let reliability = average(|judgment| judgment.reliability_score);
    let direction = average(|judgment| judgment.directional_score);

    let stance = if direction >= MIN_DIRECTION {
        Stance::Yes
    } else if direction <= -MIN_DIRECTION {
        Stance::No
    } else {
        Stance::Neutral
    };
    let agreed = most_common(judgments.iter().map(|judgment| judgment.evidence_role))
        .filter(|(_, votes)| *votes > 1 || judgments.len() == 1);
    let proposed = agreed.map_or(
        match stance {
            Stance::Yes => EvidenceRole::DirectSupport,
            Stance::No => EvidenceRole::DirectContradiction,
            Stance::Neutral => EvidenceRole::Background,
        },
        |(role, _)| role,
    );
    let role = guarded_role(topic, source, fact, proposed);

    let voted = most_common(judgments.iter().map(|judgment| judgment.strength)).map(|(strength, _)| strength);
    let combined = direction.abs() * relevance * reliability;
    let strength = if combined >= 0.48 && voted == Some(Strength::Strong) {
        Strength::Strong
    } else if combined >= 0.20 || voted == Some(Strength::Medium) {
        Strength::Medium
    } else {
        Strength::Weak
    };

    let mut rationale = format!(
        "Model adjudication average: direction {direction:+.2}, relevance {relevance:.2}, reliability {reliability:.2}."
    );
    let reasons: Vec<_> = judgments
        .iter()
        .map(|judgment| py::strip(&judgment.rationale))
        .filter(|reason| !reason.is_empty())
        .take(2)
        .collect();
    if !reasons.is_empty() {
        rationale = format!("{rationale} {}", reasons.join(" / "));
    }

    let exclusion = exclusion_reason(topic, source, role);
    let clear = relevance >= MIN_RELEVANCE
        && reliability >= MIN_RELIABILITY
        && stance != Stance::Neutral
        && judgments.iter().any(|judgment| judgment.used_in_scoring);
    let used_in_scoring = exclusion.is_none() && clear;
    FactorMappingDraft {
        stance: if used_in_scoring { stance } else { Stance::Neutral },
        strength,
        evidence_role: role,
        used_in_scoring,
        exclusion_reason: exclusion.or_else(|| {
            (!clear).then(|| {
                "Model judges treated this as context, unreliable, or too weakly directional.".into()
            })
        }),
        rationale: Some(rationale),
    }
}

/// The value seen most often. The first one wins a tie.
fn most_common<T: Copy + PartialEq>(values: impl Iterator<Item = T>) -> Option<(T, usize)> {
    let mut counts: Vec<(T, usize)> = Vec::new();
    for value in values {
        match counts.iter_mut().find(|(known, _)| *known == value) {
            Some((_, count)) => *count += 1,
            None => counts.push((value, 1)),
        }
    }
    counts.into_iter().rev().max_by_key(|(_, count)| *count)
}

/// The mapping by fixed rules, for when no model answers.
pub fn fixed_mapping(topic: &Topic, source: &Source, fact: &FactClaim) -> FactorMappingDraft {
    let role = fact.evidence_role;
    let text = &fact.normalized_fact;
    let excluded = |strength, reason: String, rationale| FactorMappingDraft {
        stance: Stance::Neutral,
        strength,
        evidence_role: role,
        used_in_scoring: false,
        exclusion_reason: Some(reason),
        rationale: Some(rationale),
    };
    if fact.verifier_status == VerifierStatus::Rejected {
        return excluded(
            Strength::Weak,
            "This fact was rejected during verification.".into(),
            format!("{text} was rejected during verification and was not scored."),
        );
    }
    let stance = match role {
        EvidenceRole::DirectSupport => Stance::Yes,
        EvidenceRole::DirectContradiction => Stance::No,
        EvidenceRole::Outcome | EvidenceRole::Commentary => topic.stance(text),
        _ => Stance::Neutral,
    };
    let strength = fixed_strength(topic, source, fact);
    let exclusion = exclusion_reason(topic, source, role);
    if exclusion.is_some() || stance == Stance::Neutral {
        return excluded(
            strength,
            exclusion.unwrap_or_else(|| "This fact is contextual rather than directional.".into()),
            format!("{text} adds context but was not scored directionally."),
        );
    }
    FactorMappingDraft {
        stance,
        strength,
        evidence_role: role,
        used_in_scoring: true,
        exclusion_reason: None,
        rationale: Some(format!("{text} supports the {} case.", stance.as_str().to_uppercase())),
    }
}

/// Why a fact with this role may not move the estimate. `None` means that it may.
fn exclusion_reason(topic: &Topic, source: &Source, role: EvidenceRole) -> Option<String> {
    let policy = &topic.rules.directional_scoring_policy;
    let domain = source.domain.as_deref().unwrap_or_default();
    let domain = domain.strip_prefix("www.").unwrap_or(domain).to_lowercase();
    if cues::SOCIAL_DOMAINS.contains(&domain.as_str()) && !scoring::is_social(source) {
        return Some("Social-platform pages scraped as web results are contextual only.".into());
    }
    let reason = match role {
        EvidenceRole::Background | EvidenceRole::Timing | EvidenceRole::Sentiment => {
            "Background, timing, and sentiment facts are contextual only."
        }
        EvidenceRole::Procedural => "Procedural developments widen uncertainty but do not score direction.",
        EvidenceRole::Commentary => commentary_exclusion(policy["commentary_mode"].as_str(), source),
        _ => "",
    };
    if !reason.is_empty() {
        return Some(reason.into());
    }
    if source.source_kind == SourceKind::ManualSocial {
        return Some("Manual social inputs are contextual-only.".into());
    }
    if source.source_kind == SourceKind::LiveSocial && !scoring::source_is_eligible(source) {
        return Some("Only official or high-trust social inputs may score direction.".into());
    }
    if !strings(&policy["allowed_roles"]).any(|allowed| allowed == role.as_str()) {
        return Some(format!(
            "{} facts do not score direction for this claim family.",
            title_case(&role.as_str().replace('_', " "))
        ));
    }
    None
}

fn commentary_exclusion(mode: Option<&str>, source: &Source) -> &'static str {
    let tier = source.source_tier;
    let expert = matches!(
        tier,
        SourceTier::ExpertAnalysis | SourceTier::OfficialPrimary | SourceTier::OfficialStatement
    );
    match mode.unwrap_or("none") {
        "none" => "Commentary is not directional for this claim family.",
        "expert_only" if !expert => "Only expert-analysis or official commentary can score direction here.",
        _ if scoring::is_social(source)
            && !matches!(tier, SourceTier::OfficialSocial | SourceTier::HighTrustSocial) =>
        {
            "Lower-trust social commentary is modifier-only."
        }
        _ => "",
    }
}

fn title_case(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        let (first, rest) = word.split_at(word.len().min(1));
        first.to_uppercase() + rest
    });
    words.collect::<Vec<_>>().join(" ")
}

fn fixed_strength(topic: &Topic, source: &Source, fact: &FactClaim) -> Strength {
    // Only an outcome or a direct role can be stronger than weak.
    if !matches!(
        fact.evidence_role,
        EvidenceRole::Outcome | EvidenceRole::DirectSupport | EvidenceRole::DirectContradiction
    ) || fact.directness == Directness::Background
    {
        return Strength::Weak;
    }
    let strong = fact.verifier_status == VerifierStatus::Supported
        && fact.directness == Directness::Direct
        && !matches!(source.source_tier, SourceTier::ExpertAnalysis | SourceTier::ReputableNews)
        && !matches!(topic.rules.claim_family, ClaimFamily::MacroPolicy | ClaimFamily::NarrativeManual);
    if strong { Strength::Strong } else { Strength::Medium }
}

/// How recent the source is. One without a date counts from when it was fetched.
pub fn freshness(source: &Source, now: DateTime<Utc>) -> f64 {
    match hours_since(source.published_at.unwrap_or(source.fetched_at), now) {
        ..=6.0 => 1.0,
        ..=24.0 => 0.85,
        ..=72.0 => 0.65,
        _ => 0.40,
    }
}

pub fn hours_since(time: DateTime<Utc>, now: DateTime<Utc>) -> f64 {
    let span = now - time;
    let seconds = span.num_microseconds().map_or(span.num_seconds() as f64, |us| us as f64 / 1e6);
    (seconds / 3600.0).max(0.0)
}

fn weight(fact: &FactClaim, factor: &Factor) -> f64 {
    let weight = factor.source_weight
        * scoring::strength_multiplier(factor.strength)
        * scoring::directness_multiplier(fact.directness)
        * scoring::verification_multiplier(fact.verifier_status)
        * factor.freshness_multiplier
        * factor.uniqueness_multiplier
        * factor.template_multiplier;
    py::round(weight, 4)
}
