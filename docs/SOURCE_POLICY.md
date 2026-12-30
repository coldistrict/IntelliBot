# Source quality

A claim or market description defines what has to happen. It cannot serve as its own external confirmation. The app retains context separately from evidence that can move the forecast. Check the underlying source and publication time before relying on a summary.

## How the web is searched

Copies of a market fill the results for its question. The [search step](../native/crates/pipeline/src/search.rs) therefore does not ask in the words of the market. The model that reads the rules also writes a few plain search words, such as "Iran US ceasefire talks". They should name what decides the outcome, because the name of a scheduled event alone finds calendars. Without a model, the app uses the question without its deadline.

Every question gets a search for news of the last month and one for pages of any age. Questions with official sites, court cases and elections have one more. A run keeps up to six pages. Four places belong to the news, or three when there is a third search. Reports are ranked by how well they fit the search words and how new they are. Other pages lose rank with every year of age, up to three years. Pages of equal rank keep the order of the search. Places that one kind leaves free go to the other. One site gets two places as long as others have something.

The search service often dates a page by the day on which it found it. The app therefore reads up to twelve pages at the same time and takes the [date from the page itself](../native/crates/providers/src/dates.rs) before it gives out the places. It looks at the data for search engines, the address and a line near the top. It ignores today's date, the day of an update and the dates of other stories. A report older than five weeks loses its place as news. When a page shows no date, the one from the search service stays, and the models are told where it comes from.

These pages are left out:

- A page whose title or address is the question again, also with another date or cut off with "...".
- A title that asks about an exact or open date, such as "by March 31?" or "by...?".
- A title about odds, betting, a prediction market, Polymarket or Kalshi, unless the question is about that.
- A page that quotes the rules of a market.

Official sites, the paywalled publishers and the expert forecasters that the app knows are exempt. A report that mentions odds only in its text stays. The rule can lose a real article with such a headline, and a market page with a title of its own can still slip through, so look at the sources. The Activity tab lists each search with its words, the number of pages found, rejected and kept, and the sites that were rejected.

## How a fact gets weight

The [fact pipeline](../native/crates/pipeline/src/facts.rs) extracts candidate statements, checks them against passages, assigns roles and maps them to factors. A directional factor needs a Yes or No stance and must pass the applicable role and source rules. Paywalled results require opt-in. A fact can have three kinds of influence:

- **Proof** meets or breaks a condition, or reports a decision of whoever settles the question. Every model that answers has to see it that way.
- **An indication** settles nothing but makes one side more likely, such as a price close to the threshold, the latest inflation figure or the last vote of a central bank. It counts as an indirect fact and never as a strong one. The heaviest for each side counts in full, the next one half, then a quarter and so on. All of them together stay below one strong proof from the same kind of source.
- **Context** favors neither side. That includes dates, formats, rules, moods and the description of the market. Commentary depends on the template and source.

The rules of a question can say from when on an event counts, and many markets count only what happens after they opened. An event before that day is no proof. It stays visible and can be a weak indication. The day of the event decides, or the date that the page itself shows when the text names no day. Questions for which earlier events count have no such limit. A price, count or standing without any date says nothing, so the models are told to give it a score of zero.

The [weighting rules](../native/crates/core/src/scoring.rs) start at 0.45 for official primary material, 0.30 for official statements, 0.25 for premium news, 0.24 for expert analysis and 0.20 for reputable news. These are model assumptions. Strength, directness, verification, freshness, uniqueness and the template multiply that base weight. An ambiguous fact gets half the verification weight of a supported fact. A rejected one gets zero.

OpenAI and Grok can assess a fact against its source and the question. The app averages available judgments, applies thresholds and checks the evidence role. Rules handle cases with no usable model judgments. Model agreement and publisher tier cannot guarantee that a claim is true.

## Social evidence

Optional live X research uses Grok. Grok supplies reasons for trust and relevance. The [trust filter](../native/crates/core/src/social_trust.rs) checks the account tier, category, confidence and signs of low trust. Only official or high-trust accounts can supply individual directional posts. Ordinary social pages found through web search do not qualify as news.

Individual scored social factors contribute at most ±0.18 in total log odds. A separate broad crowd signal can move the estimate even without a trusted post. It depends on direction, sample size, strength and how widely the story has already circulated. Its cap is ±0.30 and it can widen uncertainty. A run still needs a usable external source to avoid an invalid quality label.

[Follow the calculation](manual-analysis-strategy.md#reproduce-the-headline-number)
