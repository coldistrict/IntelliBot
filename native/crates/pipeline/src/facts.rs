//! Reads facts out of the sources and checks each one against its source.

use std::collections::BTreeMap;

use chrono::Datelike;
use ib_core::drafts::{ExtractedFactDraft, FactExtractionResult, VerifiedFactDraft};
use ib_core::enums::*;
use ib_core::ports::ModelCall;
use ib_core::rows::{AnalysisRequest, AnalysisRun, FactClaim, Passage, Source};
use ib_core::{Result, parallel, progress, py, scoring};

use crate::questions::is_political;
use crate::text::{expand, has_any, shared, squash, statements, terms};
use crate::topic::Topic;
use crate::{Evidence, Run, cues};

const PASSAGES_FOR_EXTRACTION: usize = 3;
const MAX_FACTS_PER_SOURCE: usize = 5;
/// Each fact costs four model calls. This keeps a run with many sources well below its limit of calls.
const MAX_FACTS: usize = 30;

impl Run<'_> {
    pub fn collect_facts<'e>(
        &self,
        request: &mut AnalysisRequest,
        topic: &Topic,
        run: &AnalysisRun,
        evidence: &'e [Evidence],
    ) -> Result<Vec<(FactClaim, &'e Source)>> {
        progress::running(
            request,
            "fact_extraction",
            "Extracting structured claims from the gathered sources.",
        );
        self.save(request)?;
        let mut extracted = parallel::map(evidence, |item| self.extract(topic, item))?;
        share_places(&mut extracted);
        let drafts: Vec<(&Evidence, usize, ExtractedFactDraft)> = evidence
            .iter()
            .zip(extracted)
            .flat_map(|(item, facts)| {
                facts.into_iter().enumerate().map(move |(index, fact)| (item, index, fact))
            })
            .collect();

        progress::complete(
            request,
            "fact_extraction",
            &format!("Extracted {} claim candidate(s) from {} source(s).", drafts.len(), evidence.len()),
        );
        progress::running(
            request,
            "fact_verification",
            "Verifying extracted claims against source context before scoring.",
        );
        self.save(request)?;
        let checks = parallel::map(&drafts, |(item, _, fact)| self.verify(topic, item, fact))?;

        let mut facts = Vec::new();
        for ((item, index, draft), check) in drafts.into_iter().zip(checks) {
            let passage = best_passage(item, &draft);
            let fact = FactClaim {
                id: 0,
                analysis_run_id: run.id,
                source_id: item.source.id,
                passage_id: passage.map(|passage| passage.id),
                uniqueness_group: Some(uniqueness_group(&item.source, &draft, index)),
                normalized_fact: draft.normalized_fact,
                exact_quote: draft.exact_quote,
                claim_type: draft.claim_type,
                directness: draft.directness,
                event_date: draft.event_date,
                extracted_timestamp: draft.extracted_timestamp,
                verifier_status: check.verifier_status,
                verifier_notes: check.verifier_notes,
                evidence_role: EvidenceRole::Background,
                created_at: py::now(),
            };
            facts.push((fact, &item.source));
        }
        progress::complete(
            request,
            "fact_verification",
            &format!("Verified {} extracted claim(s) and persisted the results.", facts.len()),
        );
        self.db.with(|s| {
            for (fact, _) in &mut facts {
                fact.insert(s)?;
            }
            request.update(s, progress::CHANGED)?;
            s.commit()
        })?;
        Ok(facts)
    }

    pub fn assign_roles(
        &self,
        request: &mut AnalysisRequest,
        topic: &Topic,
        facts: &mut [(FactClaim, &Source)],
    ) -> Result<()> {
        progress::running(
            request,
            "evidence_classification",
            "Classifying verified claims by their role in the YES/NO proposition.",
        );
        self.save(request)?;
        let roles = parallel::map(facts, |(fact, source)| self.classify_role(topic, source, fact))?;
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for ((fact, _), role) in facts.iter_mut().zip(roles) {
            fact.evidence_role = role;
            *counts.entry(role.as_str()).or_default() += 1;
        }
        let note = if counts.is_empty() {
            "No verified claims were available for evidence-role classification.".to_string()
        } else {
            let counts: Vec<_> = counts.iter().map(|(role, count)| format!("{count} {role}")).collect();
            format!("Classified evidence roles: {}", counts.join(", "))
        };
        progress::complete(request, "evidence_classification", &note);
        self.db.with(|s| {
            for (fact, _) in facts.iter() {
                fact.update(s, &["evidence_role"])?;
            }
            request.update(s, progress::CHANGED)?;
            s.commit()
        })
    }

    fn extract(&self, topic: &Topic, item: &Evidence) -> Result<Vec<ExtractedFactDraft>> {
        let source = &item.source;
        let passages = passage_context(item);
        let mut context = vec![format!("question: {}", topic.rules.question_text)];
        context.extend(topic.dates());
        context.extend([
            format!("source_title: {}", source.title.as_deref().unwrap_or_default()),
            format!("source_kind: {}", source.source_kind),
            format!("source_tier: {}", source.source_tier),
            published(source),
            format!("source_excerpt: {}", source.excerpt),
            format!("grounded_passages: {passages}"),
        ]);
        let prompt = crate::fill(include_str!("../prompts/fact_extract_v2.txt"), &context);
        let call = ModelCall::new::<FactExtractionResult>(
            "fact_extract",
            "fact_extract_v2",
            "Return JSON only. Extract up to five facts.",
            &prompt,
        );
        let answer: Option<FactExtractionResult> =
            self.ask(&*self.processor.openai, &call, py::len(&passages) > 80)?;
        let mut facts = answer.map_or_else(|| fallback_facts(topic, item), |answer| answer.facts);
        facts.truncate(MAX_FACTS_PER_SOURCE);
        for fact in &mut facts {
            fact.event_date = fact.event_date.filter(|day| day.year() >= 1900);
        }
        Ok(facts)
    }

    fn verify(&self, topic: &Topic, item: &Evidence, fact: &ExtractedFactDraft) -> Result<VerifiedFactDraft> {
        let passage = best_passage(item, fact).map_or_else(|| passage_context(item), |p| p.text.clone());
        let context = [
            format!("question: {}", topic.rules.question_text),
            format!("fact: {}", fact.normalized_fact),
            format!("quote: {}", fact.exact_quote),
            published(&item.source),
            format!("source_excerpt: {}", item.source.excerpt),
            format!("grounded_passage: {passage}"),
        ];
        let prompt = crate::fill(include_str!("../prompts/fact_verify_v2.txt"), &context);
        let call = ModelCall::new::<VerifiedFactDraft>(
            "fact_verify",
            "fact_verify_v2",
            "Return JSON only.",
            &prompt,
        );
        let worth_asking = py::len(&context.join("\n")) > 120;
        let answer = self.ask(&*self.processor.openai, &call, worth_asking)?;
        Ok(answer.unwrap_or_else(|| fallback_check(&item.source, fact)))
    }
}

/// Whether the page itself shows no date.
pub fn is_from_search(source: &Source) -> bool {
    source.metadata_json["date_from"] == "search"
}

/// The day of a source, for the prompts.
pub fn published(source: &Source) -> String {
    let day = source.published_at.map(|time| time.date_naive().to_string());
    let doubt = if is_from_search(source) {
        " (from the search service, which sometimes gives the day on which it found the page)"
    } else {
        ""
    };
    format!("source_published: {}{doubt}", day.as_deref().unwrap_or("unknown"))
}

pub fn event_day(fact: &FactClaim) -> String {
    fact.event_date.map_or("unknown".into(), |time| time.date_naive().to_string())
}

/// Cut every list to the same length, so that all of them together keep to the limit.
pub fn share_places<T>(lists: &mut [Vec<T>]) {
    let total = |most: usize| lists.iter().map(|list| list.len().min(most)).sum::<usize>();
    let most = (1..=MAX_FACTS_PER_SOURCE).rev().find(|most| total(*most) <= MAX_FACTS).unwrap_or(1);
    lists.iter_mut().for_each(|list| list.truncate(most));
}

pub fn passage_context(item: &Evidence) -> String {
    if item.passages.is_empty() {
        return item.source.excerpt.clone();
    }
    let passages = item.passages.iter().take(PASSAGES_FOR_EXTRACTION).map(|passage| {
        format!(
            "[passage {} | relevance {:.2}] {}",
            passage.passage_index, passage.relevance_score, passage.text
        )
    });
    passages.collect::<Vec<_>>().join("\n\n")
}

/// The passage a fact most likely came from.
pub fn best_passage<'e>(item: &'e Evidence, fact: &ExtractedFactDraft) -> Option<&'e Passage> {
    let fact_terms = terms(&fact.normalized_fact);
    let quote_terms = terms(&fact.exact_quote);
    let quote = fact.exact_quote.to_lowercase();
    let quote = py::strip(&quote);
    let score = |passage: &Passage| {
        let words = terms(&passage.text);
        let quoted = !quote.is_empty() && passage.text.to_lowercase().contains(quote);
        let base = if quoted { 5.0 } else { 0.0 };
        base + shared(&fact_terms, &words) as f64 * 0.6 + shared(&quote_terms, &words) as f64 * 0.9
    };
    let mut best: Option<(f64, &Passage)> = None;
    for passage in &item.passages {
        let score = score(passage);
        if best.is_none_or(|(highest, _)| score > highest) {
            best = Some((score, passage));
        }
    }
    best.map(|(_, passage)| passage)
}

/// Facts with the same group repeat each other, so only the first one counts in full.
pub fn uniqueness_group(source: &Source, fact: &ExtractedFactDraft, index: usize) -> String {
    if let Some(url) = source.canonical_url.as_ref().filter(|url| !url.is_empty()) {
        return url.clone();
    }
    let day = fact.extracted_timestamp.map_or("nodate".to_string(), |time| time.date_naive().to_string());
    let domain = source.domain.as_deref().unwrap_or("None");
    let hash = py::sha256(&format!("{}|{domain}|{day}|{index}", fact.normalized_fact.to_lowercase()));
    hash[..24].to_string()
}

/// Sentences that share a word with the question, for when no model answers.
pub fn fallback_facts(topic: &Topic, item: &Evidence) -> Vec<ExtractedFactDraft> {
    let source = &item.source;
    let candidates: Vec<&str> = if !item.possible_facts.is_empty() {
        item.possible_facts.iter().map(String::as_str).collect()
    } else if item.passages.is_empty() {
        statements(&source.excerpt)
    } else {
        item.passages.iter().take(PASSAGES_FOR_EXTRACTION).flat_map(|p| statements(&p.text)).collect()
    };
    let is_input = source.source_kind == SourceKind::ManualInput;
    let mut facts = Vec::new();
    for sentence in candidates {
        let sentence = squash(sentence);
        let lowered = sentence.to_lowercase();
        if py::len(&sentence) < 20 || has_any(&lowered, cues::LOW_SIGNAL) {
            continue;
        }
        if !is_input && !topic.question.is_empty() && shared(&topic.question, &terms(&expand(&sentence))) == 0
        {
            continue;
        }
        let claim_type = if is_input {
            ClaimType::RuleNote
        } else if scoring::is_social(source) {
            ClaimType::SocialSignal
        } else if is_forecast(topic, &lowered) {
            ClaimType::Forecast
        } else {
            ClaimType::Fact
        };
        let directness = match source.source_kind {
            SourceKind::News | SourceKind::PremiumNews => Directness::Indirect,
            _ if claim_type == ClaimType::SocialSignal && source.source_tier == SourceTier::GenericSocial => {
                Directness::Background
            }
            _ => Directness::Direct,
        };
        facts.push(ExtractedFactDraft {
            normalized_fact: sentence.trim_end_matches('.').to_string(),
            exact_quote: py::first(&sentence, 400).to_string(),
            claim_type,
            directness,
            extracted_timestamp: None,
            event_date: None,
        });
        if facts.len() == MAX_FACTS_PER_SOURCE {
            break;
        }
    }
    facts
}

fn is_forecast(topic: &Topic, lowered: &str) -> bool {
    const POLLING: &[&str] = &[
        "advantage",
        "favored",
        "favorite",
        "favorites",
        "forecast",
        "forecasters",
        "generic ballot",
        "poll",
        "polling",
        "projected",
        "rating",
    ];
    has_any(lowered, &["will ", "expects"])
        || (is_political(&topic.rules.question_text) && has_any(lowered, POLLING))
}

pub fn fallback_check(source: &Source, fact: &ExtractedFactDraft) -> VerifiedFactDraft {
    let excerpt = source.excerpt.to_lowercase();
    let text = fact.normalized_fact.to_lowercase();
    let (verifier_status, notes) = if !text.is_empty() && excerpt.contains(py::first(&text, 40)) {
        (VerifierStatus::Supported, None)
    } else if source.source_kind == SourceKind::ManualSocial {
        (
            VerifierStatus::Ambiguous,
            Some("Manual social input is treated as lower-confidence evidence in v1."),
        )
    } else if py::len(&excerpt) > 40 {
        (VerifierStatus::Supported, None)
    } else {
        (VerifierStatus::Rejected, Some("Source excerpt was too thin to verify the extracted fact."))
    };
    VerifiedFactDraft { verifier_status, verifier_notes: notes.map(str::to_string) }
}
