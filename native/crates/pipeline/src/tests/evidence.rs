//! What a question means, which sources fit it and which side a fact supports.

use ib_core::drafts::EvidenceAdjudicationDraft;

use super::*;
use crate::factors::{combine, fixed_mapping};
use crate::facts::fallback_facts;
use crate::passages::{chunks, contamination, document_text};
use crate::questions::news_subject;
use crate::retrieval::{repeats_market, search, search_relevance, search_requests};
use crate::roles::{corrected_role, fallback_role};
use crate::text::{domain, expand, terms};
use crate::topic::Topic;

const RESTART: &str = "Will the war in Iran automatically restart after the cease fire?";
const MANAGER: &str = "Will Mourinho become the next manager of Real Madrid?";
const LAWSUIT: &str = "Will Anthropic win its lawsuit against the dod?";
const ORDER: &str = "Will the supreme court side with Trump EO on birthright citizenship?";
const CEASEFIRE: &str = "US x Iran effective ceasefire continues through January 8, 2027?";
const INVASION: &str = "Will the U.S. invade Cuba in 2026?";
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
    let found = search(&FakeSearch { results, is_down: false }, &topic, HOUSE, false);
    let urls: Vec<_> = found.iter().map(|result| result.url.as_str()).collect();
    assert_eq!(urls, ["https://b.org", "https://a.org"]);
    assert!(search(&FakeSearch { is_down: true, ..FakeSearch::default() }, &topic, HOUSE, false).is_empty());
}

#[test]
fn a_question_without_official_sites_also_searches_the_news() {
    let searches = |question, family, official_domains| {
        let rules = RuleParse { official_domains, ..rules(question, family) };
        let requests = search_requests(&Topic::new(&rules));
        requests.into_iter().map(|r| (r.query, r.max_results, r.topic)).collect::<Vec<_>>()
    };
    let none = || json!([]);
    assert_eq!(
        searches(CEASEFIRE, ClaimFamily::NarrativeManual, none()),
        [
            ("US Iran effective ceasefire continues latest news".into(), 6, "news"),
            (CEASEFIRE.into(), 4, "general"),
        ]
    );
    // Searches of official sites stay as they were.
    let event = "Will Apple announce a foldable iPhone by June 2027?";
    let sites = json!(["sec.gov"]);
    assert_eq!(searches(event, ClaimFamily::OfficialEvent, sites), [(event.into(), 4, "general")]);
    let without_sites = searches(event, ClaimFamily::OfficialEvent, none());
    assert_eq!(without_sites[0], ("Apple announce a foldable iPhone latest news".into(), 6, "news"));

    for (question, subject) in [
        (INVASION, "the U.S. invade Cuba"),
        ("Will Messi play in the 2026 World Cup?", "Messi play in the 2026 World Cup"),
        ("Will Iran strike Israel before the end of March, 2027?", "Iran strike Israel"),
        ("Will Theresa May return?", "Theresa May return"),
    ] {
        assert_eq!(news_subject(question), subject);
    }
}

/// What two real runs found: the same sites and titles, with texts written in the style of
/// those pages.
fn pages_about_the_market() -> [(&'static str, Vec<SearchSource>); 2] {
    let page = |url, title, text| result(url, title, text, SourceTier::ReputableNews);
    let ceasefire = vec![
        page(
            "https://wyldmarkets.com/a",
            "US x Iran effective ceasefire continues through January 8, 2027? — 47% YES · WyldMarkets",
            "Yes 47% No 53%. Trading volume $1.2M.",
        ),
        page(
            "https://predictioncircle.com/a",
            "US x Iran Effective Ceasefire Continues Through January 8, 2027",
            "Event Snapshot. Total Volume $1.2M, 24h Change +2%, Liquidity $80K.",
        ),
        page("https://alphio.ai/a", "US-Iran effective ceasefire continues through...?", "January 8: 47%."),
        page(
            "https://www.probly.com/a",
            "US-Iran effective ceasefire continues through...? | PROBLY Prediction Market",
            "This market will resolve to \"Yes\" if no qualifying strike happens.",
        ),
    ];
    let invasion = vec![
        page(
            "https://www.lines.com/a",
            "Will the U.S. invade Cuba in 2026? Prediction Market Odds | Lines.com",
            "The market has fallen to 20.5% after a peak in March.",
        ),
        page(
            "https://futuresearch.ai/a",
            "Will the U.S. invade Cuba in 2026? — FutureSearch",
            "Probability: 15%. Strongest Arguments for Yes. Key Uncertainties.",
        ),
        page(
            "https://polymarket.com/event/a",
            "Will the U.S. invade Cuba in 2026? Trading Odds & Predictions",
            "Yes 6%. $8.9M Vol.",
        ),
        page(
            "https://factually.co/a",
            "Is the U.S. Planning to Invade Cuba?",
            "The Pentagon said that no invasion of Cuba is planned. One prediction market gave it a 6% chance.",
        ),
    ];
    [(CEASEFIRE, ceasefire), (INVASION, invasion)]
}

#[test]
fn copies_of_the_market_and_other_forecasts_are_no_sources() {
    let kept = pages_about_the_market().map(|(question, results)| {
        let rules = rules(question, ClaimFamily::NarrativeManual);
        let found = search(&FakeSearch { results, is_down: false }, &Topic::new(&rules), question, false);
        found.into_iter().map(|result| result.url).collect::<Vec<_>>()
    });
    assert_eq!(kept, [vec![], vec!["https://factually.co/a".to_string()]]);

    // They also take no place from a real article that the search ranked below them.
    let [(question, copies), _] = pages_about_the_market();
    let copies = (0..9).map(|number| {
        let copy = &copies[number % copies.len()];
        SearchSource { url: format!("{}{number}", copy.url), ..copy.clone() }
    });
    let article =
        result("https://news.org/a", "Truce holds", "Iran kept to the ceasefire.", SourceTier::ReputableNews);
    let results = copies.chain([article.clone()]).collect();
    // The same holds for every template.
    for (family, template, sites) in [
        (ClaimFamily::NarrativeManual, TemplateKey::NarrativeManual, json!([])),
        (ClaimFamily::LegalCase, TemplateKey::LegalCase, json!(["justice.gov"])),
        (ClaimFamily::MacroPolicy, TemplateKey::MacroPolicy, json!(["bls.gov"])),
        (ClaimFamily::OfficialEvent, TemplateKey::OfficialEvent, json!(["sec.gov"])),
    ] {
        let rules =
            RuleParse { template_detected: template, official_domains: sites, ..rules(question, family) };
        let client = FakeSearch { results: Vec::clone(&results), is_down: false };
        assert_eq!(
            search(&client, &Topic::new(&rules), question, false),
            std::slice::from_ref(&article),
            "{family}"
        );
    }
}

/// Paywalled articles take no place either, unless the user asked for them.
#[test]
fn paywalled_results_leave_room_for_others() {
    let rules = rules(CEASEFIRE, ClaimFamily::NarrativeManual);
    let page =
        |host, title, tier| result(&format!("https://{host}/a"), title, "Iran kept the ceasefire.", tier);
    let mut results: Vec<_> = (0..4)
        .map(|number| {
            page(
                format!("{number}.wsj.com"),
                "US Iran effective ceasefire continues",
                SourceTier::PremiumNews,
            )
        })
        .collect();
    results.push(page("news.org".to_string(), "Truce holds", SourceTier::ReputableNews));
    let client = FakeSearch { results, is_down: false };
    let count = |with_premium| {
        let found = search(&client, &Topic::new(&rules), CEASEFIRE, with_premium);
        found.iter().filter(|result| result.source_tier == SourceTier::PremiumNews).count()
    };
    assert_eq!((count(false), count(true)), (0, 4));
    assert_eq!(search(&client, &Topic::new(&rules), CEASEFIRE, false).len(), 1);
}

#[test]
fn reporting_that_mentions_a_market_stays() {
    use SourceTier::*;
    for (asked, title, text, tier) in [
        (
            CEASEFIRE,
            "Iran truce holds as talks resume in Islamabad",
            "Both sides kept to the ceasefire. Traders on Polymarket put the odds of it lasting at 47%.",
            ReputableNews,
        ),
        (
            CEASEFIRE,
            "Prediction markets under fire after bets on the Iran ceasefire",
            "Trading volume on Polymarket rose to $40M before the strike, a lawmaker said.",
            ReputableNews,
        ),
        // Even a headline that is the whole question may belong to a report.
        (
            INVASION,
            "Will the US invade Cuba in 2026? What we know",
            "The Pentagon said that no invasion is planned. Troops arrived at Guantanamo Bay.",
            ReputableNews,
        ),
        (
            INVASION,
            "Press briefing on Cuba",
            "The Secretary said that the United States has no plan to invade Cuba.",
            OfficialPrimary,
        ),
        // The political searches ask for these forecasters by name.
        (
            HOUSE,
            "Will the Republicans win the House in the 2026 midterms?",
            "Our forecast gives Republicans a 41% chance.",
            ExpertAnalysis,
        ),
    ] {
        assert!(!repeats_market(asked, &result("https://a.org", title, text, tier)), "{title}");
    }
    let own_forecast = result(
        "https://a.org",
        "Will the Republicans win the House in the 2026 midterms?",
        "Our forecast gives Republicans a 41% chance.",
        ReputableNews,
    );
    assert!(repeats_market(HOUSE, &own_forecast));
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
