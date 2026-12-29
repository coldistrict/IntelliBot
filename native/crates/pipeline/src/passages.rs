//! Fetches the text of each source and keeps the passages that fit the question.

use ib_core::enums::*;
use ib_core::ledger::{self, Event};
use ib_core::rows::{AnalysisRequest, AnalysisRun, Document, Passage, Source};
use ib_core::{Result, parallel, progress, py};
use serde_json::json;

use crate::text::{expand_lower, normalize, pattern, sentences, shared, squash, terms};
use crate::topic::Topic;
use crate::{Evidence, Run};

const TARGET_PASSAGE_CHARS: usize = 900;
const LONGEST_WHOLE_PARAGRAPH: usize = 1260;
const MIN_PASSAGE_CHARS: usize = 160;
const MAX_PASSAGES_PER_SOURCE: usize = 6;

impl Run<'_> {
    /// Keep the sources that say something about the question, each with its best passages.
    pub fn ground(
        &self,
        request: &mut AnalysisRequest,
        topic: &Topic,
        run: &AnalysisRun,
        mut evidence: Vec<Evidence>,
    ) -> Result<Vec<Evidence>> {
        if evidence.is_empty() {
            return Ok(evidence);
        }
        progress::running(
            request,
            "retrieval",
            &format!("Grounding {} source(s) into cleaned documents and ranked passages.", evidence.len()),
        );
        self.save(request)?;

        let pages = self.processor.enable_remote_calls.then_some(&*self.processor.pages);
        let texts = parallel::map(&evidence, |item| {
            let read = || pages?.read(address(&item.source)?);
            let text = item.page.clone().or_else(read).and_then(|page| page.text);
            Ok(document_text(&item.source, text.as_deref()))
        })?;
        self.db.with(|s| {
            for (item, (text, extractor)) in evidence.iter_mut().zip(texts) {
                let source = &mut item.source;
                let ranked = ranked_passages(topic, source, &text);
                let is_relevant = ranked.iter().any(|(_, score)| *score > 0.0);
                source.exclusion_reason =
                    contamination(&text).or((!is_relevant).then_some("zero_relevance")).map(str::to_string);
                if let Some(reason) = &source.exclusion_reason {
                    source.update(s, &["exclusion_reason"])?;
                    let detail = json!({"source_id": source.id, "lane": source.lane, "reason": reason});
                    let event = Event::new("retrieval", "source_gate", ExecutionResultMode::Skipped);
                    ledger::record(s, &self.ctx, Event { detail, ..event })?;
                    continue;
                }
                let now = py::now();
                let canonical_url = source.canonical_url.clone().filter(|url| !url.is_empty());
                let mut document = Document {
                    id: 0,
                    analysis_run_id: run.id,
                    source_id: source.id,
                    canonical_url: canonical_url.or_else(|| source.url.clone()),
                    title: source.title.clone(),
                    domain: source.domain.clone(),
                    extractor: Some(extractor.into()),
                    content_hash: py::sha256(&text),
                    word_count: py::words(&text).count() as i32,
                    content_text: text,
                    fetched_at: now,
                    created_at: now,
                };
                document.insert(s)?;
                for (index, (text, relevance_score)) in ranked.into_iter().enumerate() {
                    let mut passage = Passage {
                        id: 0,
                        analysis_run_id: run.id,
                        source_id: source.id,
                        document_id: document.id,
                        passage_index: index as i32 + 1,
                        relevance_score,
                        text,
                        created_at: now,
                    };
                    passage.insert(s)?;
                    item.passages.push(passage);
                }
            }
            s.commit()
        })?;
        evidence.retain(|item| item.source.exclusion_reason.is_none());
        Ok(evidence)
    }
}

/// A page that shows a robot check or an error instead of its text.
pub fn contamination(text: &str) -> Option<&'static str> {
    const MARKERS: &[(&str, &str)] = &[
        ("captcha", "captcha_or_bot_block"),
        ("you are a bot", "captcha_or_bot_block"),
        ("usted es un bot", "captcha_or_bot_block"),
        ("access denied", "access_denied"),
        ("enable javascript and cookies", "bot_block"),
        ("cloudflare ray id", "bot_block"),
    ];
    let text = squash(&text.to_lowercase());
    MARKERS.iter().find(|(marker, _)| text.contains(marker)).map(|(_, reason)| *reason)
}

/// Where to read a source that is a web page.
pub fn address(source: &Source) -> Option<&str> {
    let is_page =
        matches!(source.source_kind, SourceKind::Official | SourceKind::News | SourceKind::PremiumNews);
    source.url.as_deref().filter(|url| is_page && !url.is_empty())
}

/// The text of the page, or the search excerpt when the page gives too little.
pub fn document_text(source: &Source, page: Option<&str>) -> (String, &'static str) {
    let fallback = normalize(&[
        source.metadata_json["raw_text"].as_str(),
        Some(&source.excerpt),
        source.title.as_deref(),
        source.url.as_deref(),
    ]);
    let text = normalize(&[page]);
    if py::len(&text) >= (py::len(&fallback) / 2).max(300) {
        // The Python library that read pages before. Stored rows already use its name.
        return (text, "trafilatura");
    }
    (fallback, "excerpt_fallback")
}

/// The best passages first, each with its score.
pub fn ranked_passages(topic: &Topic, source: &Source, text: &str) -> Vec<(String, f64)> {
    let mut chunks = chunks(text);
    if chunks.is_empty() {
        chunks = vec![normalize(&[Some(&source.excerpt)])];
    }
    let mut ranked: Vec<_> = chunks
        .into_iter()
        .filter(|chunk| !chunk.is_empty())
        .map(|chunk| {
            let score = relevance(topic, source, &chunk);
            (chunk, score)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| py::len(&b.0).cmp(&py::len(&a.0))));
    ranked
}

/// Cut a text into passages of about 900 characters, at the ends of paragraphs or sentences.
pub fn chunks(text: &str) -> Vec<String> {
    pattern!(PARAGRAPH_END, r"\n{2,}");
    let text = normalize(&[Some(text)]);
    let mut segments = Vec::new();
    for paragraph in PARAGRAPH_END.split(&text).map(py::strip).filter(|part| !part.is_empty()) {
        if py::len(paragraph) <= LONGEST_WHOLE_PARAGRAPH {
            segments.push(paragraph);
        } else {
            segments.extend(sentences(paragraph));
        }
    }

    let mut joined: Vec<String> = Vec::new();
    let mut length = 0;
    for segment in segments {
        let added = py::len(segment);
        match joined.last_mut() {
            Some(chunk) if length + added + 2 <= TARGET_PASSAGE_CHARS => {
                chunk.push(' ');
                chunk.push_str(segment);
                length += added + 2;
            }
            _ => {
                joined.push(segment.to_string());
                length = added;
            }
        }
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for chunk in joined {
        let chunk = normalize(&[Some(&chunk)]);
        match chunks.last_mut() {
            Some(last) if py::len(&chunk) < MIN_PASSAGE_CHARS => {
                *last = normalize(&[Some(&format!("{last} {chunk}"))]);
            }
            _ if seen.contains(&chunk) => {}
            _ => {
                seen.push(chunk.clone());
                chunks.push(chunk);
            }
        }
    }
    chunks.truncate(MAX_PASSAGES_PER_SOURCE);
    chunks
}

pub fn relevance(topic: &Topic, source: &Source, passage: &str) -> f64 {
    let lowered = expand_lower(passage);
    let words = terms(&lowered);
    let mut score = shared(&words, &topic.question) as f64 * 0.35;
    score += shared(&words, &topic.yes) as f64 * 0.55;
    score += shared(&words, &topic.no) as f64 * 0.55;
    if !topic.action.is_empty() && lowered.contains(&topic.action) {
        score += 0.3;
    }
    for _ in topic.entities.iter().filter(|entity| lowered.contains(*entity)) {
        score += 0.35;
    }
    if matches!(source.source_tier, SourceTier::OfficialPrimary | SourceTier::OfficialStatement) {
        score += 0.15;
    }
    py::round(score, 4)
}
