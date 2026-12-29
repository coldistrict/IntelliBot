# Source quality

A claim or market description defines what has to happen. It cannot serve as its own external confirmation. The app retains context separately from evidence that can move the forecast. Check the underlying source and publication time before relying on a summary.

## Pages that repeat the market

A web search for a market's question mostly finds the market itself, copied by other sites. The [search step](../native/crates/pipeline/src/retrieval.rs) leaves out pages that show a prediction market, betting odds or their own forecast of the same question. It recognizes them by address, title and excerpt. A report that mentions Polymarket or odds in passing stays, and so do official sites, the paywalled publishers and the expert forecasters that the app knows. An unusual page can still slip through, so look at the sources.

The search asks for more results than it keeps. Unless the question is limited to official sites, or is a legal or election question with searches of its own, one more search looks for recent news.

## How a fact gets weight

The [fact pipeline](../native/crates/pipeline/src/facts.rs) extracts candidate statements, checks them against passages, assigns roles and maps them to factors. A directional factor needs a Yes or No stance and must pass the applicable role and source rules. Background, timing and sentiment remain context. Commentary depends on the template and source. Paywalled results require opt-in.

The [weighting rules](../native/crates/core/src/scoring.rs) start at 0.45 for official primary material, 0.30 for official statements, 0.25 for premium news, 0.24 for expert analysis and 0.20 for reputable news. These are model assumptions. Strength, directness, verification, freshness, uniqueness and the template multiply that base weight. An ambiguous fact gets half the verification weight of a supported fact. A rejected one gets zero.

OpenAI and Grok can assess a fact against its source and the question. The app averages available judgments, applies thresholds and checks the evidence role. Rules handle cases with no usable model judgments. Model agreement and publisher tier cannot guarantee that a claim is true.

## Social evidence

Optional live X research uses Grok. Grok supplies reasons for trust and relevance. The [trust filter](../native/crates/core/src/social_trust.rs) checks the account tier, category, confidence and signs of low trust. Only official or high-trust accounts can supply individual directional posts. Ordinary social pages found through web search do not qualify as news.

Individual scored social factors contribute at most ±0.18 in total log odds. A separate broad crowd signal can move the estimate even without a trusted post. It depends on direction, sample size, strength and how widely the story has already circulated. Its cap is ±0.30 and it can widen uncertainty. A run still needs a usable external source to avoid an invalid quality label.

[Follow the calculation](manual-analysis-strategy.md#reproduce-the-headline-number)
