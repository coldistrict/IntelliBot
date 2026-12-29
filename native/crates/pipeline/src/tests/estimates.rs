//! From scored factors to a probability, a recommendation and the texts about them.

use chrono::Duration;
use ib_core::drafts::SocialIntelDraft;
use ib_core::{deadline, scoring};

use super::*;
use crate::Findings;
use crate::blind::blind_prompt;
use crate::brief::{brief_context, fallback_brief};
use crate::forecast::{Estimate, numeric_gate, priced_in, qualitative_label, recommend, score};
use crate::publish::quality;
use crate::social::tidy;

fn supported(id: i32, source_id: i32) -> FactClaim {
    let text = "The filing was confirmed.";
    FactClaim { id, source_id, ..fact(text, ClaimType::Fact, Directness::Direct) }
}

fn mood(label: ConsensusLabel, strength: ConsensusStrength, phase: NarrativePhase) -> SocialIntelSummary {
    SocialIntelSummary {
        id: 1,
        analysis_run_id: 1,
        consensus_label: label,
        consensus_strength: strength,
        narrative_phase: phase,
        summary: "Many smaller accounts lean YES before official sources weigh in.".into(),
        key_themes: json!(["early flow"]),
        trusted_accounts_count: 0,
        broad_posts_sampled: 34,
        created_at: py::now(),
    }
}

/// Two news sources, one for each side.
fn two_sided(work: impl Fn(&[Evidence], &[(FactClaim, &Source)])) {
    let items = [
        Evidence::new(news(SourceTier::ReputableNews, "Policy odds moved higher.")),
        Evidence::new(Source { id: 2, ..news(SourceTier::ExpertAnalysis, "The court remains cautious.") }),
    ];
    let facts = [(supported(1, 1), &items[0].source), (supported(2, 2), &items[1].source)];
    work(&items, &facts);
}

#[test]
fn a_number_is_shown_with_its_doubts() {
    let rules = rules("Will the Fed cut rates by June?", ClaimFamily::MacroPolicy);
    two_sided(|items, facts| {
        let check = |yes, no| {
            let factors = [factor(1, Stance::Yes, yes), factor(2, Stance::No, no)];
            let found = Findings {
                rules: &rules,
                market: None,
                evidence: items,
                social: None,
                facts,
                factors: &factors,
            };
            score(&found, &[], py::now())
        };
        let light = check(0.04, 0.01);
        assert!(light.estimate.is_some());
        assert_eq!(
            light.estimate_note.as_deref(),
            Some("Decision estimate shown with low confidence: net directional evidence is light")
        );
        let clear = check(0.18, 0.04);
        let estimate = clear.estimate.unwrap();
        assert!(clear.estimate_note.is_none());
        assert!(estimate.low < estimate.p && estimate.p < estimate.high && estimate.p > 0.5);
        let balanced = check(0.1, 0.1);
        assert!(balanced.estimate.is_none());
        assert_eq!(balanced.recommendation.recommendation_label, RecommendationLabel::AnalysisOnly);
    });
}

#[test]
fn one_weak_factor_still_gives_a_cautious_estimate() {
    let rules = rules("Will it happen?", ClaimFamily::GenericManual);
    two_sided(|items, facts| {
        let factors = [factor(1, Stance::Yes, 0.06)];
        let found =
            Findings { rules: &rules, market: None, evidence: items, social: None, facts, factors: &factors };
        let (allowed, note) = numeric_gate(&found, 0.06, 0.0);
        assert!(allowed);
        assert!(note.unwrap().contains("single scored directional factor"));
        assert_eq!(qualitative_label(&factors, 0.06), QualitativeLabel::LeansYes);
    });
}

#[test]
fn the_crowd_alone_can_give_an_estimate() {
    let rules = rules("Will the narrative hold?", ClaimFamily::NarrativeManual);
    let social = mood(ConsensusLabel::Bullish, ConsensusStrength::Strong, NarrativePhase::Emerging);
    let found = Findings {
        rules: &rules,
        market: None,
        evidence: &[],
        social: Some(&social),
        facts: &[],
        factors: &[],
    };
    let forecast = score(&found, &[], py::now());
    assert_eq!(forecast.qualitative_label, QualitativeLabel::LeansYes);
    assert!(forecast.estimate.is_some());
    assert!(forecast.estimate_note.unwrap().contains("broad X crowd flow"));
}

#[test]
fn an_extreme_price_keeps_the_estimate_inside_its_range() {
    let rules = RuleParse {
        clarity_score: 1.0,
        resolution_risk: 0.0,
        ..rules("Will the filing be approved?", ClaimFamily::OfficialEvent)
    };
    let items = [Evidence::new(source(SourceKind::Official, SourceTier::OfficialPrimary, "Approved."))];
    let facts = [(supported(1, 1), &items[0].source)];
    let factors = [factor(1, Stance::Yes, 0.2)];
    for middle in [0.005, 0.995] {
        let market = Market {
            yes_bid: Some(middle - 0.001),
            yes_ask: Some(middle + 0.001),
            no_ask: Some(1.0 - middle + 0.001),
            ..market("1", "Will the filing be approved?")
        };
        let found = Findings {
            rules: &rules,
            market: Some(&market),
            evidence: &items,
            social: None,
            facts: &facts,
            factors: &factors,
        };
        let estimate = score(&found, &[], py::now()).estimate.unwrap();
        assert!(estimate.low <= estimate.p && estimate.p <= estimate.high, "{estimate:?}");
        assert_eq!(estimate.p, py::round(scoring::sigmoid(scoring::logit(Some(middle)) + 0.2), 4));
    }
}

#[test]
fn an_edge_is_measured_against_the_price_one_would_pay() {
    let rules = rules("Will an approval happen?", ClaimFamily::OfficialEvent);
    let market = Market { yes_ask: Some(0.4), no_ask: Some(0.62), ..market("1", "Will an approval happen?") };
    two_sided(|items, facts| {
        let found = Findings {
            rules: &rules,
            market: Some(&market),
            evidence: items,
            social: None,
            facts,
            factors: &[],
        };
        let advice = |low, high, risk| {
            let estimate = Some(Estimate { p: 0.58, low, high });
            recommend(&found, estimate, None, ConfidenceLabel::Medium, risk, QualitativeLabel::LeansYes)
        };
        let lean = advice(0.55, 0.62, PricedInRiskLabel::Low);
        assert_eq!(lean.recommendation_label, RecommendationLabel::LeanYes);
        assert_eq!((lean.edge_yes, lean.edge_no), (Some(0.13), Some(-0.26)));
        let priced = advice(0.55, 0.62, PricedInRiskLabel::High);
        assert_eq!(priced.recommendation_label, RecommendationLabel::NoEdge);
        let narrow = advice(0.41, 0.62, PricedInRiskLabel::Low);
        assert_eq!(narrow.recommendation_label, RecommendationLabel::NoEdge);
    });
}

fn price(observed_at: chrono::DateTime<chrono::Utc>, price: f64) -> MarketPricePoint {
    MarketPricePoint {
        id: 0,
        market_id: 1,
        token_id: "yes".into(),
        outcome: "yes".into(),
        price,
        observed_at,
        fetched_at: observed_at,
    }
}

#[test]
fn only_a_move_after_the_evidence_is_attributed_to_it() {
    let now = py::now();
    let prices = [price(now - Duration::hours(2), 0.40), price(now + Duration::hours(1), 0.51)];
    let published = |published_at| {
        [Evidence::new(Source {
            published_at: Some(published_at),
            ..source(SourceKind::Official, SourceTier::OfficialPrimary, "Catalyst")
        })]
    };
    let (risk, signal) = priced_in(&prices, &published(now - Duration::hours(1)), None, now);
    assert_eq!(risk, PricedInRiskLabel::High);
    assert_eq!((&signal["attributed"], &signal["movement"]), (&json!(true), &json!(0.11)));
    let (_, signal) = priced_in(&prices, &published(now + Duration::hours(2)), None, now);
    assert_eq!(signal["basis"], "source_age_fallback");
}

#[test]
fn a_story_everyone_knows_is_priced_in() {
    let social = mood(ConsensusLabel::Bullish, ConsensusStrength::Strong, NarrativePhase::PricedIn);
    let (risk, signal) = priced_in(&[], &[], Some(&social), py::now());
    assert_eq!(risk, PricedInRiskLabel::High);
    assert_eq!(signal["basis"], "social_narrative");
    let (risk, signal) = priced_in(&[], &[], None, py::now());
    assert_eq!((risk, &signal["basis"]), (PricedInRiskLabel::Medium, &json!("missing_evidence_time")));
}

fn social_draft(summary: &str, themes: &[&str]) -> SocialIntelDraft {
    serde_json::from_value(json!({
        "consensus_label": "bullish",
        "consensus_strength": "strong",
        "narrative_phase": "emerging",
        "summary": summary,
        "key_themes": themes,
        "trusted_accounts_count": 3,
        "broad_posts_sampled": 34,
    }))
    .unwrap()
}

#[test]
fn a_social_answer_is_cleaned_before_it_is_saved() {
    let mut draft = social_draft(
        "Ceasefire chatter is skeptical.<grok:render type=\"render_inline_citation\">\
         <argument name=\"citation_id\">46</argument></grok:render>",
        &["skepticism<grok:render>hidden</grok:render>", "<argument>1</argument>"],
    );
    tidy(&mut draft);
    assert_eq!(draft.summary, "Ceasefire chatter is skeptical.");
    assert_eq!(draft.key_themes, ["skepticism"]);
    assert_eq!(draft.trusted_accounts_count, 0);
    assert_eq!(draft.consensus_strength, ConsensusStrength::Strong);

    let mut claims_trust = social_draft("Trusted accounts lean YES.", &[]);
    tidy(&mut claims_trust);
    assert!(claims_trust.summary.starts_with("Live X discussion was sampled, but no trusted-account posts"));
}

#[test]
fn the_brief_has_the_numbers_as_python_wrote_them() {
    let rules = rules("Will the Fed cut rates by June?", ClaimFamily::MacroPolicy);
    two_sided(|items, facts| {
        let mut factors = vec![factor(1, Stance::Yes, 0.18), factor(2, Stance::No, 0.04)];
        factors[0].rationale = Some("It's likely.".into());
        factors[1].used_in_scoring = false;
        let mut found =
            Findings { rules: &rules, market: None, evidence: items, social: None, facts, factors: &factors };
        let forecast = score(&found, &[], py::now());
        let context = brief_context(&found, &forecast);
        for line in [
            "market_title: n/a",
            "numeric_estimate_available: True",
            "p_hat_yes_probability: 0.5449",
            "p_no_probability: 0.4551",
            "sources: [None, None]",
            "scored_yes_factors: [\"It's likely.\"]",
            "scored_no_factors: []",
            "contextual_factors: ['The evidence is recent.']",
            "crowd_signal_evidence: 0.0",
        ] {
            assert!(context.iter().any(|found| found == line), "{line} is missing in {context:#?}");
        }
        let brief = fallback_brief(&found, &forecast);
        assert_eq!(
            brief.final_summary,
            "Will the Fed cut rates by June? is currently assessed at YES 54.5% / NO 45.5%. \
             Top YES evidence: It's likely.. Top NO evidence: limited evidence so far."
        );
        found.factors = &[];
        let forecast = score(&found, &[], py::now());
        assert!(brief_context(&found, &forecast).contains(&"p_hat_yes_probability: None".to_string()));
        assert!(fallback_brief(&found, &forecast).final_summary.contains("reads as insufficient basis."));
    });
}

#[test]
fn the_blind_question_never_mentions_the_market() {
    let rules = rules("Will the tariff take effect by September?", ClaimFamily::OfficialEvent);
    let market = market("1", "Secret market title");
    let items = [Evidence::new(news(SourceTier::OfficialPrimary, "Signed."))];
    let facts = [(supported(1, 1), &items[0].source)];
    let factors = [factor(1, Stance::Yes, 0.2)];
    let mut found = Findings {
        rules: &rules,
        market: Some(&market),
        evidence: &items,
        social: None,
        facts: &facts,
        factors: &factors,
    };
    let prompt = blind_prompt(&found);
    assert!(prompt.contains("Never use market prices"));
    assert!(prompt.contains(
        "- stance=yes strength=strong source_tier=official_primary fact: The filing was confirmed."
    ));
    assert!(!prompt.contains("Secret") && !prompt.contains("0.4"));
    found.factors = &[];
    assert!(blind_prompt(&found).contains("verified_evidence:\n- none gathered\n\nEstimate"));
}

#[test]
fn rejected_or_missing_sources_lower_the_quality() {
    let event = ExecutionEvent {
        id: 1,
        request_id: 1,
        analysis_run_id: Some(1),
        stage_key: "rule_parse".into(),
        event_kind: "model_call".into(),
        provider: None,
        model: None,
        task_name: Some("rule_parse".into()),
        prompt_version: None,
        result_mode: ExecutionResultMode::Model,
        cache_hit: false,
        attempt_count: 1,
        latency_ms: 1,
        prompt_tokens: 0,
        completion_tokens: 0,
        estimated_cost_usd: 0.0,
        error_class: None,
        detail_json: json!({}),
        created_at: py::now(),
    };
    let good = news(SourceTier::ReputableNews, "Text");
    let step = |task: &str, result_mode| ExecutionEvent {
        task_name: Some(task.into()),
        result_mode,
        ..event.clone()
    };
    // The blind read is an extra. Its failure says nothing about the forecast.
    let extra = [event.clone(), step("blind_probability", ExecutionResultMode::Failed)];
    assert_eq!(quality(&extra, std::slice::from_ref(&good), true), (RunQuality::Clean, vec![]));
    let core = [step("rule_parse", ExecutionResultMode::DeterministicFallback)];
    let replaced = json!({"code": "deterministic_fallback", "tasks": ["rule_parse"]});
    assert_eq!(quality(&core, std::slice::from_ref(&good), true), (RunQuality::Warning, vec![replaced]));
    let blocked = Source { id: 2, exclusion_reason: Some("bot_block".into()), ..good.clone() };
    let input = source(SourceKind::ManualInput, SourceTier::GenericSocial, "Claim");
    let events = [event];
    assert_eq!(quality(&events, std::slice::from_ref(&good), true), (RunQuality::Clean, vec![]));
    let rejected = json!({"code": "retrieval_contamination_rejected", "source_ids": [2]});
    assert_eq!(
        quality(&events, &[good, blocked.clone()], true),
        (RunQuality::Warning, vec![rejected.clone()])
    );
    // Posts from X alone are usable, but no web source stands behind the forecast.
    let post = source(SourceKind::LiveSocial, SourceTier::HighTrustSocial, "Text");
    let only_posts = json!({"code": "no_independent_web_source"});
    assert_eq!(quality(&events, &[input.clone(), post], true), (RunQuality::Warning, vec![only_posts]));
    let nothing = json!({"code": "no_usable_retrieval"});
    assert_eq!(quality(&events, &[input, blocked], true), (RunQuality::Invalid, vec![rejected, nothing]));
}

#[test]
fn social_posts_count_only_from_trusted_accounts_and_only_a_little() {
    let official =
        source(SourceKind::LiveSocial, SourceTier::OfficialSocial, "Official confirmation posted on X.");
    let pasted =
        source(SourceKind::ManualSocial, SourceTier::ReporterSocial, "Reporter expects movement soon.");
    assert!(scoring::source_is_eligible(&official));
    assert!(!scoring::source_is_eligible(&pasted));

    let facts = [supported(11, 1), supported(12, 1)];
    let factors = [factor(11, Stance::Yes, 0.6), factor(12, Stance::No, 0.9)];
    let facts = facts.iter().map(|fact| (fact.id, fact)).collect();
    let total = |source: &Source| scoring::capped_evidence(&factors, &facts, &[(1, source)].into());
    assert_eq!(total(&official), -0.18);
    assert_eq!(py::round(total(&news(SourceTier::ReputableNews, "Text")), 4), -0.3);
}

#[test]
fn a_close_deadline_widens_the_range() {
    let now = py::now();
    let extra = |days| deadline::horizon(Some(now + Duration::days(days)), now).unwrap().amount;
    assert_eq!([3, 30, 180, 181].map(extra), [0.06, 0.03, 0.01, 0.0]);
    assert!(deadline::horizon(None, now).is_none());
}
