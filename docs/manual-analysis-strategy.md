# From a question to a scored forecast

## Choose a question

Open **New Analysis** and supply a custom claim, a Polymarket URL or a numeric market ID. For an event with multiple markets, choose the specific Yes/No question in **Markets**. The [form](../native/app/Screens/NewAnalysisScreen.swift) also accepts a deadline, a template and source preferences.

For claims, **Preview Market Matches** lets you check the wording before a run. The [matcher](../native/crates/core/src/matching.rs) links a market by itself only if its title asks the same question in other words, with the same direction, numbers, dates and names. Any other market has to be selected by hand. Read the resolution rules yourself, especially for similar questions with different deadlines. Switch off **Link a matching market** to keep the claim separate.

An analysis joins a queue, and the report shows each stage as the [pipeline](../native/crates/pipeline/src/lib.rs) finishes it. Running a linked question again requests fresh market data. **History** opens the latest attempt. Earlier forecast records and journals stay separate.

## Inspect the evidence

1. **Rules.** The parser identifies the question, Yes and No conditions, the period in which events count and potential ambiguity. Templates cover official events, macro policy, legal cases, narrative questions and general claims. Template choice affects retrieval, permitted evidence roles and uncertainty.
2. **Sources.** Search results, economic data and optional X research depend on [configured providers](SETUP.md#what-leaves-your-mac). The claim and market rules supply context. The app ranks passages, flags contamination and can use excerpts when full text is unavailable.
3. **Facts.** It checks candidate statements against passages and labels them supported, ambiguous or rejected. This measures support in the text. A source can still be wrong or out of date.
4. **Direction.** For eligible material, the app can combine judgments from OpenAI and Grok about relevance, reliability and direction. When model judgments are unavailable, rules can take over. A procedural update, for example, can explain a court case without supporting either outcome. A fact that settles nothing can still make one side more likely. The report calls it an indication and gives it less weight.

Open **Calculation** in a report for the rules, factors, uncertainty and recommendation math, and **Evidence** for every source. **Show in Calculation** leads from a reason to its factor. See the [source policy](SOURCE_POLICY.md) for weights and exclusions.

## Reproduce the headline number

The point estimate `p_hat` always refers to **Yes**. The [scorer](../native/crates/core/src/scoring.rs) starts with the midpoint of the Yes bid and ask. Without a usable pair it starts at 50%. That starting point alone cannot produce a numeric research forecast.

```text
prior       = (yes_bid + yes_ask) / 2
log_odds    = ln(prior / (1 - prior))
p_hat       = 1 / (1 + exp(-(log_odds + evidence)))
```

The signed weights of eligible factors add to the log odds. The social contribution and crowd adjustment have separate caps. The combined update is limited to ±2.5. The app withholds the number when there is no qualifying directional signal or the absolute net update is below 0.02. It also does so when nothing but [indications](SOURCE_POLICY.md#how-a-fact-gets-weight) is there and no market price to correct. A single factor can be enough, with a caution.

In the [Aurora Line example](../README.md#why-618-yes-can-still-mean-no-edge), the official timetable adds 0.45 and the signal fault subtracts 0.13. Adding 0.32 to the log odds of 0.54 gives 0.6178 after conversion back to probability. Subtracting the prior gives 0.0778, displayed as +7.8 percentage points. The [blind read](BLIND_READ.md) is calculated separately.

The uncertainty band reflects the template, rule clarity, resolution risk, [deadline and market reaction](HORIZON_POLICY.md), source coverage, contradictions and pricing conditions. It is a heuristic range. See [price comparisons](EDGE_THESIS.md) for how the app uses it.

## Understand quality labels

The [execution ledger](../native/crates/core/src/ledger.rs) records provider calls, cache hits, fallbacks and stage results. The [final stage](../native/crates/pipeline/src/publish.rs) saves a local forecast snapshot, including the quote, available estimates and quality. “Published” means recorded in the local database. Nothing is posted to Polymarket.

| Quality | Interpretation |
| --- | --- |
| Clean | No tracked quality warning. Check the evidence even on a clean run. |
| Warning | A fallback, failed step, excluded source, lack of directional evidence or lack of any web source can warrant review. Eligible scores still count. |
| Invalid | No usable source beyond input context. The report explains the exclusion. |
| Unknown | Missing quality information, including some older records. Excluded from scoring. |

## Scoring resolved markets

The [outcome tracker](../native/crates/providers/src/outcomes.rs) checks linked markets on startup and hourly by default. **Scoreboard > Check for Resolutions** does it at once. A deadline passing is insufficient. The [market client](../native/crates/providers/src/polymarket.rs) requires a closed market, complementary 1/0 settlement prices and no conflicting resolution status. A missing or inconclusive response leaves the question pending.

The [scoreboard](../native/crates/providers/src/scoreboard.rs) uses clean and warning snapshots. Unlinked forecasts have no market outcome to score. Each market counts once, with its first eligible forecast, because later runs know more and repeat the same outcome. **Model or market** says "Too early to tell" until 30 markets have resolved.

- **Brier score** is the mean squared difference between the probability of Yes and the outcome (1 for Yes, 0 for No). For the train opening on time, `(0.6178 - 1)² ≈ 0.1461`. A constant 50% forecast scores 0.25. Smaller is better.
- **Head-to-head** compares the model and the market on the resolved markets that have both a forecast and an original midpoint. The other rows use their own available estimates. [Earlier versions of the blind read](BLIND_READ.md) have a separate row. Check the sample sizes.
- **You, before research** scores the first estimate you saved in the journal. **Your decisions right** counts how often your Yes or No decision after reading matched the outcome. No bet is omitted. Nothing stops you from writing an entry after reading the report.
- **Direction right** checks which side of 50% the point estimate fell on. Ties are skipped. **Simulated profit** models a $100 stake on each eligible lean at its saved ask. A win returns $100 divided by the entry price, including the stake. A loss costs $100. There are no fills, fees or slippage in this simulation.

These comparisons describe saved forecasts. They cannot establish predictive skill from a small, selected or repeated sample.
