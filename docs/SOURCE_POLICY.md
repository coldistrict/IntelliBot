# Source quality

A claim or market description defines what has to happen. It cannot serve as its own external confirmation. The app retains context separately from evidence that can move the forecast. Check the underlying source and publication time before relying on a summary.

## How the web is searched

Copies of a market fill the results for its question. The [search step](../native/crates/pipeline/src/search.rs) therefore does not ask in the words of the market. The model that reads the rules also writes a few plain search words, such as "Iran US ceasefire talks". Without a model, the app uses the question without its deadline.

Every question gets a search for news of the last month and one for pages of any age. Questions with official sites, court cases and elections have one more. A run reads up to six pages. Four places belong to the news, or three when there is a third search. Reports are ranked by how well they fit the search words and how new they are. Places that one kind leaves free go to the other. One site gets two places as long as others have something.

These pages are left out:

- A page whose title or address is the question again, also with another date or cut off with "...".
- A title that asks about an exact or open date, such as "by March 31?" or "by...?".
- A title about odds, betting, a prediction market, Polymarket or Kalshi, unless the question is about that.
- A page that quotes the rules of a market.

Official sites, the paywalled publishers and the expert forecasters that the app knows are exempt. A report that mentions odds only in its text stays. The rule can lose a real article with such a headline, and a market page with a title of its own can still slip through, so look at the sources. The Activity tab lists each search with its words, the number of pages found, rejected and kept, and the sites that were rejected.

## How a fact gets weight

The [fact pipeline](../native/crates/pipeline/src/facts.rs) extracts candidate statements, checks them against passages, assigns roles and maps them to factors. A directional factor needs a Yes or No stance and must pass the applicable role and source rules. Background, timing and sentiment remain context. Commentary depends on the template and source. Paywalled results require opt-in.

The [weighting rules](../native/crates/core/src/scoring.rs) start at 0.45 for official primary material, 0.30 for official statements, 0.25 for premium news, 0.24 for expert analysis and 0.20 for reputable news. These are model assumptions. Strength, directness, verification, freshness, uniqueness and the template multiply that base weight. An ambiguous fact gets half the verification weight of a supported fact. A rejected one gets zero.

OpenAI and Grok can assess a fact against its source and the question. The app averages available judgments, applies thresholds and checks the evidence role. Rules handle cases with no usable model judgments. Model agreement and publisher tier cannot guarantee that a claim is true.

## Social evidence

Optional live X research uses Grok. Grok supplies reasons for trust and relevance. The [trust filter](../native/crates/core/src/social_trust.rs) checks the account tier, category, confidence and signs of low trust. Only official or high-trust accounts can supply individual directional posts. Ordinary social pages found through web search do not qualify as news.

Individual scored social factors contribute at most ±0.18 in total log odds. A separate broad crowd signal can move the estimate even without a trusted post. It depends on direction, sample size, strength and how widely the story has already circulated. Its cap is ±0.30 and it can widen uncertainty. A run still needs a usable external source to avoid an invalid quality label.

[Follow the calculation](manual-analysis-strategy.md#reproduce-the-headline-number)
