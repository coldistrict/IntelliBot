//! Which X accounts may count as evidence.

use serde_json::Value;

use crate::enums::SourceTier;

const OFFICIAL_MIN_CONFIDENCE: f64 = 0.65;
const HIGH_TRUST_MIN_CONFIDENCE: f64 = 0.82;

const TRUSTED_CATEGORIES: &[&str] = &[
    "academic",
    "agency",
    "analyst",
    "court",
    "data provider",
    "domain expert",
    "economist",
    "election analyst",
    "expert",
    "government",
    "institution",
    "institutional",
    "journalist",
    "judge",
    "legal expert",
    "lawmaker",
    "newsroom",
    "official",
    "pollster",
    "regulator",
    "reporter",
    "researcher",
    "subject-matter expert",
];

const LOW_TRUST: &[&str] = &[
    "activist",
    "advocacy",
    "anonymous",
    "commentator",
    "conservative media personality",
    "conservative voice",
    "entertainer",
    "fan account",
    "influencer",
    "left-leaning",
    "liberal media personality",
    "meme",
    "media personality",
    "opinion",
    "partisan",
    "podcast",
    "political personality",
    "political voice",
    "pundit",
    "right-leaning",
    "rumor",
    "speculator",
    "trader",
];

pub fn is_trusted(tier: SourceTier, confidence: Option<f64>, category: &str, reason: &str) -> bool {
    let has = |text: &str, terms: &[&str]| terms.iter().any(|term| text.contains(term));
    let category = category.trim().to_lowercase();
    let combined = format!("{category} {}", reason.trim().to_lowercase());
    if has(&combined, LOW_TRUST) {
        return false;
    }
    match tier {
        SourceTier::OfficialSocial => confidence.is_none_or(|c| c >= OFFICIAL_MIN_CONFIDENCE),
        SourceTier::HighTrustSocial => {
            confidence.is_some_and(|c| c >= HIGH_TRUST_MIN_CONFIDENCE) && has(&category, TRUSTED_CATEGORIES)
        }
        _ => false,
    }
}

/// The same check for a saved source.
pub fn metadata_is_trusted(tier: SourceTier, metadata: &Value) -> bool {
    let text = |key: &str| metadata[key].as_str().unwrap_or_default();
    is_trusted(tier, metadata["trust_confidence"].as_f64(), text("account_category"), text("trust_reason"))
}
