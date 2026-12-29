//! What the models answer. Reading a reply is as tolerant as Pydantic was: `"0.8"` is a
//! number and unknown fields are ignored, but a wrong value rejects the reply.

use chrono::{DateTime, Utc};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::enums::*;
use crate::ports::Schema;
use crate::py;

pub trait Draft: DeserializeOwned + Serialize {
    const NAME: &'static str;
    const SCHEMA: &'static str;

    /// Limits that the types cannot express.
    fn check(&self) -> Result<(), String> {
        Ok(())
    }

    fn read(value: Value) -> Result<Self, String> {
        let draft: Self = serde_json::from_value(value).map_err(|error| error.to_string())?;
        draft.check()?;
        Ok(draft)
    }

    fn schema() -> Schema {
        Schema {
            name: Self::NAME,
            json: Self::SCHEMA,
            validate: |value| serde_json::to_value(Self::read(value)?).map_err(|error| error.to_string()),
        }
    }
}

macro_rules! draft {
    ($type:ident $(, $check:expr)?) => {
        impl Draft for $type {
            const NAME: &'static str = stringify!($type);
            const SCHEMA: &'static str = include_str!(concat!("../schemas/", stringify!($type), ".json"));
            $(fn check(&self) -> Result<(), String> {
                let check: fn(&Self) -> Result<(), String> = $check;
                check(self)
            })?
        }
    };
}

fn within(name: &str, value: f64, low: f64, high: f64) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!("{name} must be between {low} and {high}"))
    }
}

fn float<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let value = Value::deserialize(d)?;
    match &value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        _ => None,
    }
    .ok_or_else(|| D::Error::custom("not a number"))
}

fn int<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    let value = float(d)?;
    if value.fract() == 0.0 && value.abs() <= f64::from(i32::MAX) {
        Ok(value as i32)
    } else {
        Err(D::Error::custom("not a whole number"))
    }
}

fn boolean<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let text = match Value::deserialize(d)? {
        Value::Bool(flag) => return Ok(flag),
        Value::String(text) => text.to_lowercase(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    };
    match text.as_str() {
        "1" | "1.0" | "true" | "yes" | "on" | "y" | "t" => Ok(true),
        "0" | "0.0" | "false" | "no" | "off" | "n" | "f" => Ok(false),
        _ => Err(D::Error::custom("not true or false")),
    }
}

pub mod time {
    use super::*;

    pub fn serialize<S: Serializer>(time: &DateTime<Utc>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&py::json_time(*time))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DateTime<Utc>, D::Error> {
        optional_time::deserialize(d)?.ok_or_else(|| D::Error::custom("a time is missing"))
    }
}

pub mod optional_time {
    use super::*;

    pub fn serialize<S: Serializer>(time: &Option<DateTime<Utc>>, s: S) -> Result<S::Ok, S::Error> {
        time.map(py::json_time).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<DateTime<Utc>>, D::Error> {
        let time = match Value::deserialize(d)? {
            Value::Null => return Ok(None),
            Value::String(text) => py::parse_time(&text),
            Value::Number(seconds) => seconds.as_i64().and_then(|s| DateTime::from_timestamp(s, 0)),
            _ => None,
        };
        time.map(Some).ok_or_else(|| D::Error::custom("not a time"))
    }
}

/// A time that a reply can do without. One that cannot be read counts as missing.
mod spare_time {
    use super::*;

    pub use super::optional_time::serialize;

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<DateTime<Utc>>, D::Error> {
        Ok(optional_time::deserialize(Value::deserialize(d)?).unwrap_or_default())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScoringPolicy {
    pub allowed_roles: Vec<EvidenceRole>,
    pub commentary_mode: String,
    pub procedural_mode: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleParseDraft {
    pub question_text: String,
    pub event: String,
    #[serde(default)]
    pub entity_names: Vec<String>,
    pub action: String,
    pub claim_family: ClaimFamily,
    pub yes_condition: String,
    pub no_condition: String,
    #[serde(default)]
    pub deadline_text: Option<String>,
    #[serde(default, with = "optional_time")]
    pub deadline_utc: Option<DateTime<Utc>>,
    /// From when on an event counts. Empty when earlier ones count as well.
    #[serde(default, with = "spare_time")]
    pub starts_utc: Option<DateTime<Utc>>,
    #[serde(default)]
    pub timezone_text: Option<String>,
    #[serde(default)]
    pub resolution_definition: Option<String>,
    pub directional_scoring_policy: ScoringPolicy,
    #[serde(default)]
    pub official_resolution_source: Option<String>,
    #[serde(default)]
    pub fallback_sources: Vec<String>,
    #[serde(default)]
    pub official_domains: Vec<String>,
    #[serde(default)]
    pub ambiguity_flags: Vec<String>,
    #[serde(deserialize_with = "float")]
    pub clarity_score: f64,
    #[serde(deserialize_with = "float")]
    pub resolution_risk: f64,
    #[serde(deserialize_with = "boolean")]
    pub suitable_for_auto: bool,
    pub template_detected: TemplateKey,
    /// What a news report would call the event.
    #[serde(default)]
    pub search_query: String,
}
draft!(RuleParseDraft, |draft| {
    let policy = &draft.directional_scoring_policy;
    if matches!(policy.commentary_mode.as_str(), "none" | "expert_only" | "bounded")
        && policy.procedural_mode == "uncertainty_only"
    {
        Ok(())
    } else {
        Err("unknown scoring policy mode".into())
    }
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtractedFactDraft {
    pub normalized_fact: String,
    pub exact_quote: String,
    pub claim_type: ClaimType,
    pub directness: Directness,
    #[serde(default, with = "optional_time")]
    pub extracted_timestamp: Option<DateTime<Utc>>,
    /// The day on which it happened or was measured.
    #[serde(default, with = "spare_time")]
    pub event_date: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FactExtractionResult {
    #[serde(default)]
    pub facts: Vec<ExtractedFactDraft>,
}
draft!(FactExtractionResult);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifiedFactDraft {
    pub verifier_status: VerifierStatus,
    #[serde(default)]
    pub verifier_notes: Option<String>,
}
draft!(VerifiedFactDraft);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRoleDraft {
    pub evidence_role: EvidenceRole,
}
draft!(EvidenceRoleDraft);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactorMappingDraft {
    pub stance: Stance,
    pub strength: Strength,
    pub evidence_role: EvidenceRole,
    #[serde(deserialize_with = "boolean")]
    pub used_in_scoring: bool,
    #[serde(default)]
    pub exclusion_reason: Option<String>,
    #[serde(default)]
    pub rationale: Option<String>,
}
draft!(FactorMappingDraft);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceAdjudicationDraft {
    pub stance: Stance,
    pub strength: Strength,
    pub evidence_role: EvidenceRole,
    #[serde(deserialize_with = "boolean")]
    pub used_in_scoring: bool,
    #[serde(deserialize_with = "float")]
    pub relevance_score: f64,
    #[serde(deserialize_with = "float")]
    pub reliability_score: f64,
    #[serde(deserialize_with = "float")]
    pub directional_score: f64,
    pub rationale: String,
}
draft!(EvidenceAdjudicationDraft, |draft| {
    within("relevance_score", draft.relevance_score, 0.0, 1.0)?;
    within("reliability_score", draft.reliability_score, 0.0, 1.0)?;
    within("directional_score", draft.directional_score, -1.0, 1.0)
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BriefDraft {
    pub final_summary: String,
    pub why_wrong_summary: String,
}
draft!(BriefDraft);

/// Change this when the model, prompt, reasoning or averaging changes. The scoreboard keeps
/// estimates from earlier versions in their own row.
pub const BLIND_PROMPT_VERSION: &str = "blind_probability_v3";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlindProbabilityDraft {
    #[serde(deserialize_with = "float")]
    pub p_yes: f64,
    pub rationale: String,
}
draft!(BlindProbabilityDraft, |draft| within("p_yes", draft.p_yes, 0.0, 1.0));

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrustedSocialPostDraft {
    pub handle: String,
    pub display_name: String,
    pub post_url: String,
    #[serde(with = "time")]
    pub post_timestamp: DateTime<Utc>,
    pub account_category: String,
    pub trust_tier: SourceTier,
    #[serde(deserialize_with = "float")]
    pub trust_confidence: f64,
    pub relevance_reason: String,
    pub trust_reason: String,
    pub post_summary: String,
    #[serde(default)]
    pub possible_facts: Vec<String>,
    #[serde(default)]
    pub citation_urls: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SocialIntelDraft {
    pub consensus_label: ConsensusLabel,
    pub consensus_strength: ConsensusStrength,
    pub narrative_phase: NarrativePhase,
    pub summary: String,
    #[serde(default)]
    pub key_themes: Vec<String>,
    #[serde(deserialize_with = "int")]
    pub trusted_accounts_count: i32,
    #[serde(deserialize_with = "int")]
    pub broad_posts_sampled: i32,
    #[serde(default)]
    pub trusted_posts: Vec<TrustedSocialPostDraft>,
}
draft!(SocialIntelDraft);

/// A search result before it becomes a saved source.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchSource {
    pub url: String,
    pub title: Option<String>,
    pub excerpt: String,
    pub domain: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub source_tier: SourceTier,
    pub is_paywalled: bool,
    pub metadata_json: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecommendationDraft {
    pub recommendation_label: RecommendationLabel,
    pub confidence_label: ConfidenceLabel,
    pub qualitative_label: Option<QualitativeLabel>,
    pub edge_yes: Option<f64>,
    pub edge_no: Option<f64>,
    pub rationale_json: Value,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_day_that_cannot_be_read_does_not_cost_the_whole_reply() {
        let day = |day: Value| {
            let fact = json!({
                "normalized_fact": "f", "exact_quote": "q", "claim_type": "fact", "directness": "direct",
                "event_date": day,
            });
            FactExtractionResult::read(json!({"facts": [fact]})).unwrap().facts[0].event_date
        };
        assert_eq!(day(json!("2026-12-05")), py::parse_time("2026-12-05"));
        assert_eq!(day(json!("early December")), None);
        assert_eq!(day(json!(null)), None);
    }

    #[test]
    fn a_reply_is_checked_and_stored_like_pydantic() {
        let schema = EvidenceAdjudicationDraft::schema();
        let reply = json!({
            "stance": "yes", "strength": "weak", "evidence_role": "direct_signal", "used_in_scoring": true,
            "relevance_score": 1, "reliability_score": "0.5", "directional_score": 0.2,
            "rationale": "r", "extra": 1,
        });
        let role = EvidenceRole::ALL[0].as_str();
        let mut valid = reply.clone();
        valid["evidence_role"] = role.into();
        let stored = (schema.validate)(valid.clone()).unwrap();
        assert_eq!(stored["relevance_score"], json!(1.0));
        assert_eq!(stored["reliability_score"], json!(0.5));
        assert!(stored.get("extra").is_none());
        valid["directional_score"] = json!(1.2);
        assert!((schema.validate)(valid).is_err());
        assert!((schema.validate)(json!({"stance": "maybe"})).is_err());
    }
}
