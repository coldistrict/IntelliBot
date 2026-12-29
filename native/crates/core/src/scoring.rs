//! The numbers and formulas that turn evidence into a probability.

use std::collections::HashMap;

use crate::enums::*;
use crate::py;
use crate::rows::{FactClaim, Factor, SocialIntelSummary, Source};
use crate::social_trust;

pub const MAX_SOCIAL_EVIDENCE: f64 = 0.18;
const MAX_CROWD_SIGNAL_EVIDENCE: f64 = 0.30;

pub fn source_weight(tier: SourceTier) -> f64 {
    match tier {
        SourceTier::OfficialPrimary => 0.45,
        SourceTier::OfficialStatement => 0.30,
        SourceTier::ExpertAnalysis => 0.24,
        SourceTier::PremiumNews => 0.25,
        SourceTier::ReputableNews => 0.20,
        SourceTier::OfficialSocial => 0.12,
        SourceTier::HighTrustSocial => 0.10,
        SourceTier::ReporterSocial => 0.06,
        SourceTier::GenericSocial => 0.02,
    }
}

pub fn strength_multiplier(strength: Strength) -> f64 {
    match strength {
        Strength::Strong => 1.0,
        Strength::Medium => 0.65,
        Strength::Weak => 0.35,
    }
}

pub fn directness_multiplier(directness: Directness) -> f64 {
    match directness {
        Directness::Direct => 1.0,
        Directness::Indirect => 0.7,
        Directness::Background => 0.3,
    }
}

pub fn verification_multiplier(status: VerifierStatus) -> f64 {
    match status {
        VerifierStatus::Supported => 1.0,
        VerifierStatus::Ambiguous => 0.5,
        VerifierStatus::Rejected => 0.0,
    }
}

pub fn template_multiplier(template: TemplateKey) -> f64 {
    match template {
        TemplateKey::OfficialEvent => 1.0,
        TemplateKey::MacroPolicy => 0.7,
        TemplateKey::LegalCase => 0.75,
        TemplateKey::NarrativeManual => 0.55,
        TemplateKey::GenericManual => 0.6,
    }
}

pub fn base_uncertainty(template: TemplateKey) -> f64 {
    match template {
        TemplateKey::OfficialEvent => 0.08,
        TemplateKey::MacroPolicy => 0.15,
        TemplateKey::LegalCase => 0.14,
        TemplateKey::NarrativeManual => 0.22,
        TemplateKey::GenericManual => 0.20,
    }
}

pub fn sigmoid(value: f64) -> f64 {
    1.0 / (1.0 + (-value).exp())
}

pub fn logit(probability: Option<f64>) -> f64 {
    let safe = probability.unwrap_or(0.5).clamp(1e-6, 1.0 - 1e-6);
    (safe / (1.0 - safe)).ln()
}

pub fn factor_is_scored(factor: &Factor) -> bool {
    factor.used_in_scoring && matches!(factor.stance, Stance::Yes | Stance::No)
}

/// The scored factors for one side, the heaviest first.
pub fn strongest(factors: &[Factor], stance: Stance) -> Vec<&Factor> {
    let mut found: Vec<_> =
        factors.iter().filter(|factor| factor.used_in_scoring && factor.stance == stance).collect();
    found.sort_by(|a, b| b.final_weight.total_cmp(&a.final_weight));
    found
}

/// Whether a scored fact only makes one side more likely and settles nothing. The database has no
/// role for that. Of all the facts with one of these roles, only indications are scored.
pub fn is_indication(factor: &Factor) -> bool {
    factor.used_in_scoring
        && matches!(factor.evidence_role, EvidenceRole::Background | EvidenceRole::Commentary)
}

/// The role as the reports name it.
pub fn role_name(factor: &Factor) -> &'static str {
    match factor.evidence_role {
        EvidenceRole::Background if factor.used_in_scoring => "indication",
        role => role.as_str(),
    }
}

pub fn is_social(source: &Source) -> bool {
    matches!(source.source_kind, SourceKind::ManualSocial | SourceKind::LiveSocial)
}

pub fn source_is_eligible(source: &Source) -> bool {
    match source.source_kind {
        SourceKind::LiveSocial => {
            social_trust::metadata_is_trusted(source.source_tier, &source.metadata_json)
        }
        kind => kind != SourceKind::ManualSocial,
    }
}

pub fn capped_evidence(
    factors: &[Factor],
    facts: &HashMap<i32, &FactClaim>,
    sources: &HashMap<i32, &Source>,
) -> f64 {
    let (mut direct, mut social) = (0.0, 0.0);
    for factor in factors.iter().filter(|factor| factor_is_scored(factor)) {
        let source = facts.get(&factor.fact_claim_id).and_then(|fact| sources.get(&fact.source_id));
        let direction = if factor.stance == Stance::Yes { 1.0 } else { -1.0 };
        let total = if source.is_some_and(|source| is_social(source)) { &mut social } else { &mut direct };
        *total += direction * factor.final_weight;
    }
    direct + f64::clamp(social, -MAX_SOCIAL_EVIDENCE, MAX_SOCIAL_EVIDENCE)
}

pub fn has_contradiction(factors: &[Factor]) -> bool {
    let has = |stance| factors.iter().any(|factor| factor_is_scored(factor) && factor.stance == stance);
    has(Stance::Yes) && has(Stance::No)
}

/// How the general mood on X shifts the estimate. It stays small and capped.
pub struct CrowdSignal {
    pub direction: Option<ConsensusLabel>,
    pub evidence: f64,
    pub uncertainty: f64,
    pub reason: String,
}

pub fn crowd_signal(summary: Option<&SocialIntelSummary>) -> CrowdSignal {
    let none = |reason: &str| CrowdSignal {
        direction: None,
        evidence: 0.0,
        uncertainty: 0.0,
        reason: reason.to_string(),
    };
    let Some(summary) = summary else { return none("No live X crowd signal was collected.") };
    let volume = match summary.broad_posts_sampled {
        ..=0 => return none("Broad X flow is modifier-only because no broad posts were sampled."),
        1..8 => 0.35,
        8..15 => 0.70,
        _ => 1.0,
    };
    let direction = match summary.consensus_label {
        ConsensusLabel::Bullish => 1.0,
        ConsensusLabel::Bearish => -1.0,
        _ => return none("Broad X flow is modifier-only because it is not directionally clear."),
    };
    let phase = match summary.narrative_phase {
        NarrativePhase::Fresh | NarrativePhase::Emerging => 1.0,
        NarrativePhase::Crowded => 0.75,
        NarrativePhase::PricedIn => 0.55,
    };
    let (evidence, uncertainty): (f64, f64) = match summary.consensus_strength {
        ConsensusStrength::Weak => (0.045, 0.025),
        ConsensusStrength::Medium => (0.14, 0.04),
        ConsensusStrength::Strong => (0.26, 0.055),
    };
    let trust = if summary.trusted_accounts_count == 0 { 1.0 } else { 0.70 };
    let reason = format!(
        "{} {} broad X flow from {} sampled post(s), discounted for a {} narrative phase. {}",
        summary.consensus_strength,
        summary.consensus_label,
        summary.broad_posts_sampled,
        summary.narrative_phase.as_str().replace('_', " "),
        if summary.trusted_accounts_count == 0 {
            "No trusted account posts were retained, so this stays capped and widens uncertainty."
        } else {
            "Trusted account evidence remains separate from this crowd-flow modifier."
        }
    );
    CrowdSignal {
        direction: Some(summary.consensus_label),
        evidence: py::round((evidence * volume * phase).min(MAX_CROWD_SIGNAL_EVIDENCE) * direction, 4),
        uncertainty: py::round(uncertainty * volume * trust, 4),
        reason,
    }
}

pub fn social_uncertainty(summary: Option<&SocialIntelSummary>) -> f64 {
    let Some(summary) = summary else { return 0.0 };
    let signal = crowd_signal(Some(summary));
    if signal.evidence != 0.0 {
        return signal.uncertainty;
    }
    match (summary.consensus_label, summary.consensus_strength) {
        (ConsensusLabel::Mixed, _) => 0.03,
        (ConsensusLabel::Unclear, _) | (_, ConsensusStrength::Weak) => 0.02,
        _ => 0.0,
    }
}
