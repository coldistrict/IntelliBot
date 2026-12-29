//! What a question means, which sources fit it and which side a fact supports.

use ib_core::drafts::{EvidenceAdjudicationDraft, FactorMappingDraft};
use ib_core::scoring::{is_indication, role_name, strongest};

use super::*;
use crate::factors::{combine, fixed_mapping, weigh};
use crate::facts::{fallback_facts, share_places};
use crate::passages::{address, chunks, contamination, document_text};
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
fn many_sources_share_a_limit_of_facts() {
    let shared = |lengths: &[usize]| {
        let mut lists: Vec<_> = lengths.iter().map(|length| vec![(); *length]).collect();
        share_places(&mut lists);
        lists.iter().map(Vec::len).collect::<Vec<_>>()
    };
    assert_eq!(shared(&[5, 5, 0, 5, 5, 5]), [5, 5, 0, 5, 5, 5]);
    assert_eq!(shared(&[5, 5, 1, 5, 5, 5, 5, 5]), [4, 4, 1, 4, 4, 4, 4, 4]);
    assert_eq!(shared(&[5; 14]), [2; 14]);
    assert_eq!(shared(&[2; 40]), [1; 40]);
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

const BITCOIN: &str = "Will Bitcoin dip to $47,500 in December?";

/// The factor for a fact when both judges answer with this role and direction.
fn both(question: &str, fact: &FactClaim, source: &Source, role: &str, direction: f64) -> FactorMappingDraft {
    let judges = [judgment(direction, 0.8, role, "One."), judgment(direction, 0.8, role, "Two.")];
    let family = questions::detect_template(question);
    let family = if family == TemplateKey::MacroPolicy {
        ClaimFamily::MacroPolicy
    } else {
        ClaimFamily::OfficialEvent
    };
    combine(&Topic::new(&rules(question, family)), source, fact, &judges)
}

fn as_factor(id: i32, mapping: &FactorMappingDraft) -> Factor {
    Factor {
        stance: mapping.stance,
        strength: mapping.strength,
        evidence_role: mapping.evidence_role,
        used_in_scoring: mapping.used_in_scoring,
        final_weight: 0.0,
        template_multiplier: 1.0,
        ..factor(id, Stance::Yes, 0.0)
    }
}

#[test]
fn a_fact_that_settles_nothing_still_counts_when_it_favors_a_side() {
    let fed = "Will the Fed raise interest rates in January?";
    for (question, text, direction, expected) in [
        (BITCOIN, "Bitcoin traded at $47,676 on December 28.", 0.35, Some(Stance::Yes)),
        ("Will Ada Berg win the Harbor Open?", "Ada Berg lost in round seven today.", -0.3, Some(Stance::No)),
        (fed, "The Fed raised its rate by 25 basis points on December 9.", 0.3, Some(Stance::Yes)),
        // Words that once meant a mere date.
        (fed, "Its projections show a rate of 4.6% by the end of 2027.", 0.3, Some(Stance::Yes)),
        (fed, "The committee has twelve voting members.", 0.05, None),
    ] {
        let source = news(SourceTier::ReputableNews, text);
        let mapping = both(question, &reported(text), &source, "background", direction);
        assert_eq!(mapping.used_in_scoring.then_some(mapping.stance), expected, "{text}");
        let factor = as_factor(1, &mapping);
        assert_eq!(is_indication(&factor), expected.is_some());
        assert_eq!(role_name(&factor), if expected.is_some() { "indication" } else { "background" });
    }
    // Dates, moods, the question itself and social pages count for nothing, whatever the judges say.
    let text = "Bitcoin traded at $47,676 on December 28.";
    let page = news(SourceTier::ReputableNews, text);
    for role in ["timing", "procedural", "sentiment", "commentary"] {
        assert!(!both(BITCOIN, &reported(text), &page, role, 0.5).used_in_scoring, "{role}");
    }
    let input = source(SourceKind::ManualInput, SourceTier::OfficialStatement, text);
    let social = Source { domain: Some("www.youtube.com".into()), ..page.clone() };
    for source in [input, social] {
        assert!(!both(BITCOIN, &reported(text), &source, "background", 0.5).used_in_scoring);
    }
}

#[test]
fn proof_needs_the_word_of_every_judge() {
    let text = "Bitcoin fell to $47,120 on December 27.";
    let rules = rules(BITCOIN, ClaimFamily::OfficialEvent);
    let role = |one, other| {
        let judges = [judgment(0.8, 0.8, one, ""), judgment(0.8, 0.8, other, "")];
        let source = news(SourceTier::ReputableNews, text);
        combine(&Topic::new(&rules), &source, &reported(text), &judges).evidence_role
    };
    assert_eq!(role("outcome", "direct_support"), EvidenceRole::DirectSupport);
    assert_eq!(role("direct_support", "background"), EvidenceRole::Background);
    assert_eq!(role("direct_support", "timing"), EvidenceRole::Background);
}

#[test]
fn only_proof_is_strong() {
    let text = "Bitcoin fell to $47,120 on December 27.";
    for (role, expected) in [
        ("direct_support", Strength::Strong),
        ("background", Strength::Medium),
        ("commentary", Strength::Medium),
    ] {
        let judge = EvidenceAdjudicationDraft { strength: Strength::Strong, ..judgment(0.9, 0.9, role, "") };
        let rules = rules(BITCOIN, ClaimFamily::OfficialEvent);
        let source = news(SourceTier::ReputableNews, text);
        let mapping = combine(&Topic::new(&rules), &source, &reported(text), &[judge.clone(), judge]);
        assert_eq!(mapping.strength, expected, "{role}");
    }
}

#[test]
fn an_event_from_before_the_period_is_no_proof() {
    use EvidenceRole::*;
    let day = |text: &str| py::parse_time(text);
    let opened = "2026-12-24T17:17:00+00:00";
    let text = "Bitcoin fell below $47,500.";
    for (starts, event, published, expected) in [
        (opened, "2026-12-05", "2026-12-28", (Background, Strength::Weak)),
        (opened, "2026-12-23", "2026-12-28", (Background, Strength::Weak)),
        // A page cannot report what happened after its own date.
        (opened, "", "2026-12-20", (Background, Strength::Weak)),
        // Good evidence stays proof: an event of the first day or later, and one without any date.
        (opened, "2026-12-24", "2026-12-28", (DirectSupport, Strength::Medium)),
        (opened, "2026-12-27", "2026-12-28", (DirectSupport, Strength::Medium)),
        (opened, "2026-12-27", "2026-12-20", (DirectSupport, Strength::Medium)),
        (opened, "", "2026-12-28", (DirectSupport, Strength::Medium)),
        (opened, "", "", (DirectSupport, Strength::Medium)),
        // So does everything when earlier events count as well.
        ("", "2026-02-05", "2026-02-06", (DirectSupport, Strength::Medium)),
    ] {
        let rules = RuleParse {
            deadline_provenance: json!({"starts_utc": day(starts).map(py::isoformat)}),
            ..rules(BITCOIN, ClaimFamily::OfficialEvent)
        };
        let topic = Topic::new(&rules);
        let source = Source { published_at: day(published), ..news(SourceTier::ReputableNews, text) };
        let fact = FactClaim { event_date: day(event), ..reported(text) };
        let judges = [judgment(0.8, 0.8, "direct_support", ""), judgment(0.8, 0.8, "direct_support", "")];
        let mapping = combine(&topic, &source, &fact, &judges);
        assert_eq!((mapping.evidence_role, mapping.strength), expected, "{event} {published}");
        assert!(mapping.used_in_scoring, "it still says something about the time that counts");
        assert_eq!(mapping.rationale.unwrap().contains("before the period"), expected.0 == Background);

        // The date from a search shows nothing.
        let found = Source { metadata_json: json!({"date_from": "search"}), ..source.clone() };
        assert_eq!(topic.is_too_early(&found, &fact), expected.0 == Background && !event.is_empty());

        // Without a model nothing can weigh such an event, so it stays context.
        let fact = FactClaim { evidence_role: DirectSupport, ..fact };
        assert_eq!(fixed_mapping(&topic, &source, &fact).used_in_scoring, expected.0 == DirectSupport);
    }
}

#[test]
fn a_dated_event_is_not_a_schedule() {
    let question = "Will the truce between the US and Iran hold?";
    for text in ["The US struck Iran on January 3.", "The US struck Iran on July 8."] {
        let mapping = both(
            question,
            &reported(text),
            &news(SourceTier::ReputableNews, text),
            "direct_contradiction",
            -0.8,
        );
        assert_eq!((mapping.stance, mapping.evidence_role), (Stance::No, EvidenceRole::DirectContradiction));
    }
    // What is only expected is no proof.
    let text = "The White House expects a new strike this week.";
    let mapping =
        both(question, &reported(text), &news(SourceTier::ReputableNews, text), "direct_contradiction", -0.8);
    assert_eq!((mapping.stance, mapping.evidence_role), (Stance::No, EvidenceRole::Background));
}

#[test]
fn many_indications_weigh_less_than_one_proof() {
    let fact = |id, url: &str| FactClaim {
        id,
        uniqueness_group: Some(url.into()),
        ..reported("The Fed raised its rate on December 9.")
    };
    let indication = |id, stance| Factor {
        strength: Strength::Medium,
        evidence_role: EvidenceRole::Background,
        ..factor(id, stance, 0.0)
    };
    let weights = |factors: &mut [Factor], url: fn(i32) -> String| {
        let facts: Vec<_> = factors.iter().map(|factor| fact(factor.id, &url(factor.id))).collect();
        weigh(&facts.iter().collect::<Vec<_>>(), factors);
        factors.iter().map(|factor| factor.final_weight).collect::<Vec<_>>()
    };
    let own_page = |id: i32| format!("https://{id}.org");
    let mut factors: Vec<_> = (1..=12).map(|id| indication(id, Stance::Yes)).collect();
    // The strongest one counts in full wherever it stands.
    factors[0].strength = Strength::Weak;
    let many = weights(&mut factors, own_page);
    assert_eq!(many[1..4], [0.0637, 0.0318, 0.0159]);
    assert!(many[0] < 0.0001);
    assert_eq!(strongest(&factors, Stance::Yes)[0].id, 2, "a report begins with the heaviest");
    let proof = Factor { evidence_role: EvidenceRole::DirectSupport, ..factor(1, Stance::Yes, 0.0) };
    let direct = FactClaim { directness: Directness::Direct, ..fact(1, "") };
    let mut one = [proof.clone()];
    weigh(&[&direct], &mut one);
    assert!(many.iter().sum::<f64>() < one[0].final_weight, "{many:?} {}", one[0].final_weight);

    // Each side has its own count, and several from one page are no worse than from many.
    let mut sides = [indication(1, Stance::Yes), indication(2, Stance::No), indication(3, Stance::Yes)];
    assert_eq!(weights(&mut sides, |_| "https://a.org".into()), [0.0637, 0.0637, 0.0318]);
    // A second proof from one page counts a quarter, as before.
    let mut proofs = [proof.clone(), Factor { id: 2, ..proof }];
    let [first, second] = weights(&mut proofs, |_| "https://a.org".into())[..] else { panic!() };
    assert_eq!(second, py::round(first / 4.0, 4));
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
fn blocked_pages_are_recognized() {
    assert_eq!(contamination("Access denied. Cloudflare Ray ID 123"), Some("access_denied"));
    assert_eq!(contamination("Enable JavaScript and\ncookies to continue"), Some("bot_block"));
    assert_eq!(contamination("The court denied access to the file."), None);
}

#[test]
fn a_page_replaces_the_excerpt_only_when_it_says_enough() {
    let page = |kind| Source {
        url: Some("https://a.org".into()),
        ..source(kind, SourceTier::ReputableNews, "Short.")
    };
    let read = |length| document_text(&page(SourceKind::News), Some(&"é".repeat(length))).1;
    assert_eq!((read(300), read(299)), ("trafilatura", "excerpt_fallback"));
    assert_eq!(address(&page(SourceKind::News)), Some("https://a.org"));
    assert_eq!(address(&page(SourceKind::LiveSocial)), None);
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
    assert_eq!(domain(Some("http://www.bls.gov./cpi.htm")).as_deref(), Some("www.bls.gov"));
}
