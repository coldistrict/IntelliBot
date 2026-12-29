//! Asks Grok what trusted accounts and the wider crowd say on X.

use chrono::{Duration, Utc};
use ib_core::drafts::{SocialIntelDraft, TrustedSocialPostDraft};
use ib_core::enums::*;
use ib_core::ports::ModelCall;
use ib_core::rows::{AnalysisRequest, AnalysisRun, RuleParse, SocialIntelSummary, Source};
use ib_core::{Result, progress, py, social_trust};
use serde_json::json;

use crate::questions::is_political;
use crate::retrieval::blank_source;
use crate::text::{domain, pattern, squash};
use crate::topic::Topic;
use crate::{Evidence, Run};

const MAX_TRUSTED_POSTS: usize = 6;

impl Run<'_> {
    pub fn read_social(
        &self,
        request: &mut AnalysisRequest,
        topic: &Topic,
        run: &AnalysisRun,
    ) -> Result<(SocialIntelSummary, Vec<Evidence>)> {
        progress::running(
            request,
            "social_intelligence",
            "Scanning live X intelligence for trusted accounts and broader consensus.",
        );
        self.save(request)?;
        let mut draft = self.ask_about_social(topic.rules)?;
        tidy(&mut draft);

        let mut summary = SocialIntelSummary {
            id: 0,
            analysis_run_id: run.id,
            consensus_label: draft.consensus_label,
            consensus_strength: draft.consensus_strength,
            narrative_phase: draft.narrative_phase,
            summary: draft.summary,
            key_themes: draft.key_themes.into(),
            trusted_accounts_count: draft.trusted_accounts_count,
            broad_posts_sampled: draft.broad_posts_sampled,
            created_at: py::now(),
        };
        let mut posts: Vec<_> =
            draft.trusted_posts.into_iter().map(|post| post_evidence(run.id, post)).collect();
        progress::complete(
            request,
            "social_intelligence",
            &format!(
                "Captured {} trusted account post(s) and sampled {} broader X post(s).",
                posts.len(),
                summary.broad_posts_sampled
            ),
        );
        self.db.with(|s| {
            summary.insert(s)?;
            posts.iter_mut().try_for_each(|post| post.source.insert(s))
        })?;
        self.save(request)?;
        Ok((summary, posts))
    }

    fn ask_about_social(&self, rules: &RuleParse) -> Result<SocialIntelDraft> {
        let context = [
            format!("question: {}", rules.question_text),
            format!("template: {}", rules.template_detected),
            format!("claim_family: {}", rules.claim_family),
            format!("yes_condition: {}", rules.yes_condition),
            format!("no_condition: {}", rules.no_condition),
            format!("playbook: {}", playbook(rules)),
            format!("official_domains: {}", py::repr(&rules.official_domains)),
            format!("ambiguity_flags: {}", py::repr(&rules.ambiguity_flags)),
        ];
        let prompt = crate::fill(include_str!("../prompts/social_intelligence_v1.txt"), &context);
        let days = match rules.template_detected {
            TemplateKey::LegalCase => 30,
            TemplateKey::OfficialEvent => 21,
            _ => 14,
        };
        let today = Utc::now().date_naive();
        let call = ModelCall {
            tools: vec![
                json!({
                    "type": "x_search",
                    "from_date": (today - Duration::days(days)).to_string(),
                    "to_date": today.to_string(),
                }),
                json!({"type": "web_search"}),
            ],
            ..ModelCall::new::<SocialIntelDraft>(
                "social_intelligence",
                "social_intelligence_v1",
                "Return structured social-intelligence JSON only.",
                &prompt,
            )
        };
        let answer = self.ask(&*self.processor.xai, &call, true)?;
        Ok(answer.unwrap_or_else(|| fallback_social(rules.template_detected)))
    }
}

fn post_evidence(run_id: i32, post: TrustedSocialPostDraft) -> Evidence {
    let handle = py::strip(post.handle.trim_start_matches('@'));
    let metadata = json!({
        "handle": handle,
        "display_name": post.display_name,
        "account_category": post.account_category,
        "trust_confidence": post.trust_confidence,
        "relevance_reason": post.relevance_reason,
        "trust_reason": post.trust_reason,
        "citation_urls": post.citation_urls,
        "possible_facts": post.possible_facts,
        "source_scope": "trusted_timeline",
    });
    let title =
        if handle.is_empty() { post.display_name } else { format!("{} (@{handle})", post.display_name) };
    let excerpt = py::strip(&post.post_summary);
    let source = Source {
        domain: domain(Some(&post.post_url)),
        title: Some(title),
        published_at: Some(post.post_timestamp),
        content_hash: py::sha256(&format!("{}{}", post.post_url, post.post_summary)),
        canonical_url: Some(post.post_url.clone()),
        url: Some(post.post_url),
        ..blank_source(run_id, SourceKind::LiveSocial, post.trust_tier, "unknown", excerpt, metadata)
    };
    Evidence { possible_facts: post.possible_facts, ..Evidence::new(source) }
}

/// Keep only posts from trusted accounts, and remove the markup that Grok adds to its texts.
pub fn tidy(draft: &mut SocialIntelDraft) {
    let clean_all = |texts: &mut Vec<String>| {
        *texts = texts.iter().map(|text| without_markup(text)).filter(|text| !text.is_empty()).collect();
    };
    draft.trusted_posts.retain(|post| {
        matches!(post.trust_tier, SourceTier::OfficialSocial | SourceTier::HighTrustSocial)
            && social_trust::is_trusted(
                post.trust_tier,
                Some(post.trust_confidence),
                &post.account_category,
                &post.trust_reason,
            )
    });
    draft.trusted_posts.truncate(MAX_TRUSTED_POSTS);
    draft.summary = without_markup(&draft.summary);
    clean_all(&mut draft.key_themes);
    for post in &mut draft.trusted_posts {
        post.post_summary = without_markup(&post.post_summary);
        clean_all(&mut post.possible_facts);
    }
    draft.trusted_accounts_count = draft.trusted_posts.len() as i32;
    if draft.trusted_posts.is_empty() && draft.summary.to_lowercase().contains("trusted") {
        draft.summary = "Live X discussion was sampled, but no trusted-account posts met the persistence \
                         threshold. Treat this as broad crowd flow, not trusted evidence."
            .into();
    }
}

pub fn without_markup(text: &str) -> String {
    pattern!(RENDER, r"(?is)<grok:render\b[^>]*>.*?</grok:render>");
    pattern!(ARGUMENT, r"(?is)<argument\b[^>]*>.*?</argument>");
    squash(&ARGUMENT.replace_all(&RENDER.replace_all(text, " "), " "))
}

pub fn playbook(rules: &RuleParse) -> &'static str {
    match rules.template_detected {
        TemplateKey::OfficialEvent => {
            "Prioritize official regulators, company or issuer accounts, official spokespeople, \
             and specialist beat reporters only when clearly relevant."
        }
        TemplateKey::LegalCase => {
            "Prioritize specialist legal reporters, litigating parties, court-focused analysis, \
             and official legal institutions. Treat broad political chatter as low trust."
        }
        TemplateKey::MacroPolicy => {
            "Prioritize central bank officials, major macro reporters, economists, and \
             policy specialists with credible track records."
        }
        _ if is_political(&rules.question_text) => {
            "Prioritize pollsters, election forecasters, political data journalists, campaign beat \
             reporters, and credible district or chamber-control analysts. Treat broad partisan \
             cheering as crowd flow only, but do capture whether many smaller accounts are converging early."
        }
        _ => {
            "Use the most conservative trust threshold. Prefer institutional or clearly domain-expert \
             accounts and avoid overclaiming broad X consensus."
        }
    }
}

fn fallback_social(template: TemplateKey) -> SocialIntelDraft {
    let themes: &[&str] = match template {
        TemplateKey::MacroPolicy => &["fed path", "policy expectations"],
        TemplateKey::OfficialEvent => &["official confirmation", "resolution timing"],
        TemplateKey::LegalCase => &["merits", "oral-argument readout", "court posture"],
        TemplateKey::NarrativeManual => &["narrative", "consensus", "market attention"],
        TemplateKey::GenericManual => &[],
    };
    SocialIntelDraft {
        consensus_label: ConsensusLabel::Unclear,
        consensus_strength: ConsensusStrength::Weak,
        narrative_phase: NarrativePhase::Fresh,
        // `tidy` replaces this text because it contains "trusted". Python did the same.
        summary: "Live X intelligence was unavailable, so the analysis did not rely on a live consensus \
                  read from trusted accounts or broader X sentiment."
            .into(),
        key_themes: themes.iter().map(ToString::to_string).collect(),
        trusted_accounts_count: 0,
        broad_posts_sampled: 0,
        trusted_posts: Vec::new(),
    }
}
