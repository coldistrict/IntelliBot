//! What a question means, which sources fit it and which side a fact supports.

use ib_core::drafts::EvidenceAdjudicationDraft;

use super::*;
use crate::factors::{combine, fixed_mapping};
use crate::facts::fallback_facts;
use crate::passages::{chunks, contamination, document_text};
use crate::retrieval::{search, search_relevance, search_requests};
use crate::roles::{corrected_role, fallback_role};
use crate::text::{domain, expand, terms};
use crate::topic::Topic;

const RESTART: &str = "Will the war in Iran automatically restart after the cease fire?";
const MANAGER: &str = "Will Mourinho become the next manager of Real Madrid?";
const LAWSUIT: &str = "Will Anthropic win its lawsuit against the dod?";
const ORDER: &str = "Will the supreme court side with Trump EO on birthright citizenship?";
const HOUSE: &str = "Will the republicans win the house in the 2026 midterms?";

/// The final role of a fact and the side it is scored for.
fn judged(
    (question, family): (&str, ClaimFamily),
    source: &Source,
    fact: FactClaim,
    proposed: EvidenceRole,
) -> (EvidenceRole, Option<Stance>) {
    let rules = rules(question, family);
    let topic = Topic::new(&rules);
    let evidence_role = corrected_role(&topic, source, &fact, proposed);
    let mapping = fixed_mapping(&topic, source, &FactClaim { evidence_role, ..fact });
    assert!(mapping.used_in_scoring || mapping.stance == Stance::Neutral);
    (evidence_role, mapping.used_in_scoring.then_some(mapping.stance))
}

fn reported(text: &str) -> FactClaim {
    fact(text, ClaimType::Fact, Directness::Indirect)
}

fn stance(question: &str, family: ClaimFamily, text: &str) -> Stance {
    Topic::new(&rules(question, family)).stance(text)
}

#[test]
fn boilerplate_is_not_a_fact() {
    let excerpt = "Skip to main content. Official websites use .gov. \
                   Fed officials kept rates unchanged in March.";
    let rules = rules("Will the Fed cut rates by June?", ClaimFamily::MacroPolicy);
    let item = Evidence::new(source(SourceKind::Official, SourceTier::OfficialPrimary, excerpt));
    let facts = fallback_facts(&Topic::new(&rules), &item);
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].normalized_fact, "Fed officials kept rates unchanged in March");
}

#[test]
fn facts_come_from_passages_before_the_search_excerpt() {
    let rules = rules("Will the Fed cut rates by June?", ClaimFamily::MacroPolicy);
    let mut item = Evidence::new(news(SourceTier::ReputableNews, "Fed story from Reuters."));
    item.passages.push(Passage {
        id: 1,
        analysis_run_id: 1,
        source_id: 1,
        document_id: 1,
        passage_index: 1,
        relevance_score: 2.4,
        text: "Federal Reserve officials said they still expect two cuts later this year if inflation cools."
            .into(),
        created_at: py::now(),
    });
    let facts = fallback_facts(&Topic::new(&rules), &item);
    assert!(facts[0].normalized_fact.contains("expect two cuts later this year"));
}

#[test]
fn a_restated_question_is_never_evidence() {
    let question = "Will the Fed cut rates by June?";
    let note = fact(question, ClaimType::RuleNote, Directness::Direct);
    let source = news(SourceTier::ReputableNews, question);
    let result = judged((question, ClaimFamily::MacroPolicy), &source, note, EvidenceRole::DirectSupport);
    assert_eq!(result, (EvidenceRole::Background, None));
}

#[test]
fn legal_facts_count_only_when_they_bear_on_the_ruling() {
    use EvidenceRole::*;
    let expert = |text: &str| news(SourceTier::ExpertAnalysis, text);
    for (question, text, proposed, expected) in [
        (
            ORDER,
            "Section 1 of the executive order declares that birthright citizenship does not extend to certain children.",
            DirectSupport,
            (Background, None),
        ),
        (
            ORDER,
            "On Jan. 20, 2025, Trump signed an executive order ending birthright citizenship.",
            Background,
            (Background, None),
        ),
        (
            LAWSUIT,
            "A federal judge granted Anthropic's request for a preliminary injunction against the Department of Defense.",
            DirectSupport,
            (DirectSupport, Some(Stance::Yes)),
        ),
        (
            ORDER,
            "The justices did not, however, weigh in on the question at the center of the three lawsuits before the \
             court: whether the birthright citizenship order itself is constitutional.",
            DirectSupport,
            (Procedural, None),
        ),
        (
            ORDER,
            "The three other courts issued universal preliminary injunctions, which the Supreme Court held were \
             broader than necessary.",
            DirectSupport,
            (Procedural, None),
        ),
        (
            ORDER,
            "A federal appeals court upheld a block on President Trump's executive order ending birthright citizenship.",
            Background,
            (DirectContradiction, Some(Stance::No)),
        ),
    ] {
        let result = judged((question, ClaimFamily::LegalCase), &expert(text), reported(text), proposed);
        assert_eq!(result, expected, "{text}");
    }

    let text = "The Supreme Court appears likely to side against Trump on birthright citizenship.";
    let forecast = fact(text, ClaimType::Forecast, Directness::Indirect);
    let result = judged((ORDER, ClaimFamily::LegalCase), &expert(text), forecast, Background);
    assert_eq!(result, (Commentary, Some(Stance::No)));

    let text = "Citizenship of all babies born in the United States is discussed in the 14th Amendment.";
    assert_eq!(stance(ORDER, ClaimFamily::LegalCase, text), Stance::Neutral);
}

#[test]
fn a_ruling_without_a_decision_is_procedural_without_a_model_too() {
    let rules = rules(ORDER, ClaimFamily::LegalCase);
    let role =
        |text| fallback_role(&Topic::new(&rules), &news(SourceTier::ReputableNews, text), &reported(text));
    let blocked = "A federal appeals court upheld a block on President Trump's executive order ending birthright \
                   citizenship.";
    assert_eq!(role(blocked), EvidenceRole::DirectContradiction);
    let deferred = format!("{blocked} The justices did not weigh in on the merits.");
    assert_eq!(role(&deferred), EvidenceRole::Procedural);
}

#[test]
fn everyday_facts_count_only_when_they_happened_or_name_a_choice() {
    use EvidenceRole::*;
    for (question, text, proposed, expected) in [
        (
            RESTART,
            "The first scenario happens when one party tires of war and asks for peace, as Hamas did when it pushed \
             for a ceasefire with Israel in late 2023 and early 2024.",
            DirectSupport,
            (Background, None),
        ),
        (
            RESTART,
            "American forces remain postured and ready to resume major combat operations at literally a moment's \
             notice, depending on how the talks go.",
            DirectContradiction,
            (Background, None),
        ),
        (
            RESTART,
            "Iran resumed attacks after the ceasefire collapsed overnight.",
            DirectSupport,
            (DirectSupport, Some(Stance::Yes)),
        ),
        (
            RESTART,
            "The ceasefire held and negotiations continued without renewed attacks.",
            DirectContradiction,
            (DirectContradiction, Some(Stance::No)),
        ),
        (
            MANAGER,
            "Jose Mourinho is Real Madrid president Florentino Perez's top choice to succeed Alvaro Arbeloa.",
            Background,
            (DirectSupport, Some(Stance::Yes)),
        ),
        (
            MANAGER,
            "No agreement between Real Madrid and Mourinho yet.",
            Background,
            (DirectContradiction, Some(Stance::No)),
        ),
        (
            MANAGER,
            "Jose Mourinho could be in line for a surprise return as Real Madrid manager, with The Athletic reporting \
             the Portuguese coach is Madrid president Florentino Perez' preferred candidate.",
            Background,
            (DirectSupport, Some(Stance::Yes)),
        ),
    ] {
        let source = news(SourceTier::ReputableNews, text);
        let result = judged((question, ClaimFamily::GenericManual), &source, reported(text), proposed);
        assert_eq!(result, expected, "{text}");
    }
    for text in [
        "Trump criticized NATO in a social media post after the meeting but did not announce a reduction in U.S.",
        "Large-scale Israeli strikes in Lebanon are a key point of contention: Iran and mediator Pakistan said that \
         an end to fighting in Lebanon was part of the ceasefire deal, while Israel and the United States said it \
         was not.",
    ] {
        assert_eq!(stance(RESTART, ClaimFamily::GenericManual, text), Stance::Neutral, "{text}");
    }
}

#[test]
fn forecasts_and_policy_signs_support_the_right_side() {
    const CONGRESS: &str = "Will Democrats win both chambers of Congress in the 2026 midterms?";
    let politics = ClaimFamily::NarrativeManual;
    for (question, family, text, expected) in [
        (
            HOUSE,
            politics,
            "Election forecasters say Republicans are slight favorites to win the House in the 2026 midterms.",
            Stance::Yes,
        ),
        (
            HOUSE,
            politics,
            "Polling analysts say Democrats are favored to win the House in the 2026 midterms.",
            Stance::No,
        ),
        (
            HOUSE,
            politics,
            "Democrats could gain seats, but Republicans are favored to keep at least one chamber after the 2026 \
             midterms.",
            Stance::Yes,
        ),
        (
            CONGRESS,
            politics,
            "Forecast analysts say Democrats could gain seats, but Republicans are favored to keep at least one \
             chamber after the 2026 midterms.",
            Stance::No,
        ),
        (
            CONGRESS,
            politics,
            "The generic ballot is not strong enough for Democrats to be favored to win both the House and Senate.",
            Stance::No,
        ),
        (
            "Will Trump be impeached after the 2026 midterms?",
            politics,
            "Analysts say Trump impeachment after the midterms remains unlikely unless Democrats win the House and a \
             major new scandal changes congressional incentives.",
            Stance::No,
        ),
        (
            "Will the Fed cut rates by December?",
            ClaimFamily::MacroPolicy,
            "Fed no longer expected to cut until Dec 2027; 51% chance of hike by Mar 2027; hikes now > cuts.",
            Stance::No,
        ),
    ] {
        assert_eq!(stance(question, family, text), expected, "{text}");
    }
}

fn judgment(direction: f64, reliability: f64, role: &str, rationale: &str) -> EvidenceAdjudicationDraft {
    let judgment = json!({
        "stance": if direction > 0.0 { "yes" } else { "no" },
        "strength": "medium",
        "evidence_role": role,
        "used_in_scoring": true,
        "relevance_score": 0.82,
        "reliability_score": reliability,
        "directional_score": direction,
        "rationale": rationale,
    });
    serde_json::from_value(judgment).unwrap()
}

#[test]
fn two_model_judges_are_averaged() {
    let text = "Club leadership advanced Jose Mourinho's candidacy after a meeting with senior officials.";
    let rules = rules("Will Jose Mourinho be appointed manager?", ClaimFamily::GenericManual);
    let judges =
        [judgment(0.68, 0.76, "direct_support", "One."), judgment(0.72, 0.76, "direct_support", "Two.")];
    let source = news(SourceTier::ReputableNews, text);
    let mapping = combine(&Topic::new(&rules), &source, &reported(text), &judges);
    assert!(mapping.used_in_scoring);
    assert_eq!(
        (mapping.stance, mapping.strength, mapping.evidence_role),
        (Stance::Yes, Strength::Medium, EvidenceRole::DirectSupport)
    );
    assert_eq!(
        mapping.rationale.unwrap(),
        "Model adjudication average: direction +0.70, relevance 0.82, reliability 0.76. One. / Two."
    );
}

#[test]
fn an_earlier_job_is_not_evidence_against_a_new_appointment() {
    let text = "On 31 May 2010, Mourinho was unveiled as the new manager of Real Madrid.";
    let rules = rules("Will Jose Mourinho be appointed manager of Real Madrid?", ClaimFamily::GenericManual);
    let judges =
        [judgment(-1.0, 0.95, "direct_contradiction", ""), judgment(-1.0, 0.95, "direct_contradiction", "")];
    let source = news(SourceTier::ReputableNews, text);
    let mapping = combine(&Topic::new(&rules), &source, &reported(text), &judges);
    assert!(!mapping.used_in_scoring);
    assert_eq!((mapping.stance, mapping.evidence_role), (Stance::Neutral, EvidenceRole::Background));
}

#[test]
fn a_social_page_found_by_web_search_is_not_scored() {
    let rules = rules(MANAGER, ClaimFamily::GenericManual);
    let text = "Jose Mourinho will be the next coach for Real Madrid.";
    let page = Source { domain: Some("www.instagram.com".into()), ..news(SourceTier::ReputableNews, text) };
    let post = FactClaim { evidence_role: EvidenceRole::DirectSupport, ..reported(text) };
    let mapping = fixed_mapping(&Topic::new(&rules), &page, &post);
    assert!(!mapping.used_in_scoring);
    let reason = "Social-platform pages scraped as web results are contextual only.";
    assert_eq!(mapping.exclusion_reason.as_deref(), Some(reason));
}

#[test]
fn conditions_name_the_parties_and_the_challenged_order() {
    assert_eq!(entity_names(LAWSUIT), ["Anthropic"]);
    let (yes, no) = questions::conditions(LAWSUIT, ClaimFamily::LegalCase);
    assert!(yes.starts_with("YES if Anthropic wins meaningful court relief against Department of Defense"));
    assert!(no.contains("denies relief"));
    for (question, order) in [
        (ORDER, "Trump executive order on birthright citizenship"),
        ("Will the supreme court side with Biden EO on asylum?", "Biden executive order on asylum"),
    ] {
        let (yes, no) = questions::conditions(question, ClaimFamily::LegalCase);
        assert_eq!(
            yes,
            format!("YES if the court upholds, allows, or lets {order} take effect on the merits.")
        );
        assert!(no.contains("blocks, strikes down, invalidates"));
    }
    let (yes, no) = questions::conditions("Is it true?", ClaimFamily::GenericManual);
    assert_eq!((yes.as_str(), no.as_str()), ("YES if it true is true.", "NO if it true is false."));
}

#[test]
fn searches_fit_the_kind_of_question() {
    assert_eq!(detect_template(HOUSE), TemplateKey::NarrativeManual);
    let politics = rules(HOUSE, ClaimFamily::NarrativeManual);
    let requests = search_requests(&Topic::new(&politics));
    assert!(requests.iter().any(|request| request.query.contains("forecast polls")));
    assert!(requests.iter().any(|request| request.query.contains("latest election forecast")));

    let courts = json!(["supremecourt.gov", "uscourts.gov", "justice.gov"]);
    let lawsuit = RuleParse { official_domains: courts, ..rules(LAWSUIT, ClaimFamily::LegalCase) };
    let topic = Topic::new(&lawsuit);
    let requests = search_requests(&topic);
    assert_eq!(requests.len(), 2);
    assert!(requests[0].domains.is_empty());
    assert!(requests[0].query.to_lowercase().contains("department of defense"));
    assert!(requests[0].query.contains("injunction"));
    assert_eq!(requests[1].domains, ["supremecourt.gov", "uscourts.gov", "justice.gov"]);

    let relevant = result(
        "https://example.com/anthropic-dod",
        "Anthropic wins preliminary injunction in DOD fight",
        "A federal judge granted Anthropic's request for a preliminary injunction against the Department of Defense.",
        SourceTier::ReputableNews,
    );
    let other = result(
        "https://example.com/google",
        "U.S. and Plaintiff States v. Google LLC",
        "Google cited an Anthropic amicus brief in a separate antitrust case.",
        SourceTier::OfficialPrimary,
    );
    assert!(search_relevance(&topic, &relevant) > search_relevance(&topic, &other));
}

#[test]
fn a_page_found_twice_counts_once_and_a_failed_search_is_skipped() {
    let rules = rules(HOUSE, ClaimFamily::NarrativeManual);
    let topic = Topic::new(&rules);
    let page = |url, title| result(url, title, "", SourceTier::ReputableNews);
    let results = vec![page("https://a.org", "Weather"), page("https://b.org", "Republicans win the House")];
    let found = search(&FakeSearch { results, is_down: false }, &topic);
    let urls: Vec<_> = found.iter().map(|result| result.url.as_str()).collect();
    assert_eq!(urls, ["https://b.org", "https://a.org"]);
    assert!(search(&FakeSearch { is_down: true, ..FakeSearch::default() }, &topic).is_empty());
}

#[test]
fn blocked_pages_are_recognized() {
    assert_eq!(contamination("Access denied. Cloudflare Ray ID 123"), Some("access_denied"));
    assert_eq!(contamination("Enable JavaScript and\ncookies to continue"), Some("bot_block"));
    assert_eq!(contamination("The court denied access to the file."), None);
}

struct OnePage(String);

impl PageReader for OnePage {
    fn read(&self, _: &str) -> Option<String> {
        Some(self.0.clone())
    }
}

#[test]
fn a_page_replaces_the_excerpt_only_when_it_says_enough() {
    let page = |kind| Source {
        url: Some("https://a.org".into()),
        ..source(kind, SourceTier::ReputableNews, "Short.")
    };
    let read = |kind, length| document_text(&page(kind), Some(&OnePage("é".repeat(length)))).1;
    assert_eq!(read(SourceKind::News, 300), "trafilatura");
    assert_eq!(read(SourceKind::News, 299), "excerpt_fallback");
    assert_eq!(read(SourceKind::LiveSocial, 300), "excerpt_fallback");
    assert_eq!(document_text(&page(SourceKind::News), None).0, "Short.\n\nhttps://a.org");
}

#[test]
fn long_texts_are_cut_between_sentences() {
    let sentence = "The committee kept the rate where it was and gave no hint of a change. ";
    let found = chunks(&sentence.repeat(30));
    assert!(found.len() > 1);
    assert!(found.iter().all(|chunk| py::len(chunk) <= 900 && chunk.ends_with("change.")));
    assert_eq!(chunks("One line.\n\nAnother line."), ["One line. Another line."]);
}

#[test]
fn words_are_compared_in_the_singular_and_short_names_in_full() {
    let mut words: Vec<_> = terms("Policies and losses of the DOD").into_iter().collect();
    words.sort();
    assert_eq!(words, ["dod", "losse", "losses", "policies", "policy"]);
    assert!(expand("The DOD won").contains("department of defense"));
    assert_eq!(domain(Some("https://WWW.Example.org:8080/a?b")).as_deref(), Some("www.example.org:8080"));
    assert_eq!(domain(Some("no address")), None);
}
