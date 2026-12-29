# From a question to a scored forecast

## Choose a question

Open **New analysis** and supply a custom claim, a Polymarket URL or a numeric market ID. For an event with multiple markets, choose the specific Yes/No question in **Markets**. The [form](../frontend/components/analysis/manual-analysis-form.tsx) also accepts a deadline, a template and source preferences.

For claims, **Preview market matches** lets you check the wording before a run. The [matcher](../backend/app/services/market_matching.py) checks entities, dates, thresholds and other terms. A high score can allow automatic linking. Conflicting terms or close alternatives can block it. Read the resolution rules yourself, especially for similar questions with different deadlines. Switch off **Link a matching market** to keep the claim separate.

The [API](../backend/app/api/routes/analyses.py) accepts one primary input at `POST /api/analyses/manual`. It queues a request and records progress as the [processor](../backend/app/services/analysis_pipeline.py) works. Linked reruns request fresh market data. **History** opens the latest attempt. Earlier forecast records and journals stay separate.

## Inspect the evidence

1. **Rules.** The parser identifies the question, Yes and No conditions, deadline and potential ambiguity. Templates cover official events, macro policy, legal cases, narrative questions and general claims. Template choice affects retrieval, permitted evidence roles and uncertainty.
2. **Sources.** Search results, economic data and optional X research depend on [configured providers](PREREQUISITES.md#network-and-optional-providers). The claim and market rules supply context. The processor ranks passages, flags contamination and can use excerpts when full text is unavailable.
3. **Facts.** It checks candidate statements against passages and labels them supported, ambiguous or rejected. This measures support in the text. A source can still be wrong or out of date.
4. **Direction.** For eligible material, the app can combine judgments from OpenAI and Grok about relevance, reliability and direction. When model judgments are unavailable, rules can take over. A procedural update, for example, can explain a court case without supporting either outcome.

Open **How this was calculated** for source grounding, factor details, scoring, uncertainty and recommendation math. **Inspect** opens the details for an individual piece of evidence. See the [source policy](SOURCE_POLICY.md) for weights and exclusions.

## Reproduce the headline number

The point estimate `p_hat` always refers to **Yes**. The [scorer](../backend/app/services/analysis_scoring.py) starts with the midpoint of the Yes bid and ask. Without a usable pair it starts at 50%. That starting point alone cannot produce a numeric research forecast.

```text
prior       = (yes_bid + yes_ask) / 2
log_odds    = ln(prior / (1 - prior))
p_hat       = 1 / (1 + exp(-(log_odds + evidence)))
```

The signed weights of eligible factors add to the log odds. The social contribution and crowd adjustment have separate caps. The combined update is limited to ±2.5. The app can withhold the number when there is no qualifying directional signal or the absolute net update is below 0.02. A single factor can be enough, with a caution.

In the [Aurora Line example](../README.md#intellibot), the official timetable adds 0.45 and the signal fault subtracts 0.13. Adding 0.32 to the log odds of 0.54 gives 0.6178 after conversion back to probability. Subtracting the prior gives 0.0778, displayed as +7.8 percentage points. The [blind read](BLIND_READ.md) is calculated separately.

The uncertainty band reflects the template, rule clarity, resolution risk, [deadline and market reaction](HORIZON_POLICY.md), source coverage, contradictions and pricing conditions. It is a heuristic range. See [price comparisons](EDGE_THESIS.md) for how the app uses it.

## Understand quality labels

The [execution ledger](../backend/app/services/analysis_execution.py) records provider calls, cache hits, fallbacks and stage results. The [final stage](../backend/app/services/analysis_stage_briefing.py) saves a local forecast snapshot, including the quote, available estimates and quality. “Published” means recorded in the local database. Nothing is posted to Polymarket.

| Quality | Interpretation |
| --- | --- |
| Clean | No tracked quality warning. Check the evidence even on a clean run. |
| Warning | A fallback, failed step, excluded source or lack of directional evidence can warrant review. Eligible scores still count. |
| Invalid | No usable source beyond input context. The report explains the exclusion. |
| Unknown | Missing quality information, including some older records. Excluded from scoring. |

## Scoring resolved markets

The [outcome tracker](../backend/app/services/outcome_tracker.py) checks linked markets on startup and hourly by default. **Scoreboard → Check for resolutions** requests a refresh. A deadline passing is insufficient. The [market client](../backend/app/clients/polymarket_client.py) requires a closed market, complementary 1/0 settlement prices and no conflicting resolution status. A missing or inconclusive response leaves the question pending.

The [scoreboard](../backend/app/services/calibration.py) uses clean and warning snapshots. Unlinked forecasts have no market outcome to score. Eligible repeated attempts count separately, which can give a frequently revisited market more influence.

- **Brier score** is the mean squared difference between the probability of Yes and the outcome (1 for Yes, 0 for No). For the train opening on time, `(0.6178 - 1)² ≈ 0.1461`. A constant 50% forecast scores 0.25. Smaller is better.
- **Head-to-head** compares the same resolved attempts with both a forecast and an original midpoint. The all-forecasts and blind rows use their own available estimates. [Earlier versions of the blind read](BLIND_READ.md) have a separate row. Check the sample sizes.
- **You** uses the last saved entry of each type per attempt. The before entry supplies a probability. The after entry represents a Yes or No decision as 1 or 0. No bet is omitted. Journal entries are self-reported and can be added after reading the report.
- **Direction** checks which side of 50% the point estimate fell on. Ties are skipped. **Virtual P&L** models a $100 stake on each eligible lean at its saved ask. A win returns $100 divided by the entry price, including the stake. A loss costs $100. There are no fills, fees or slippage in this simulation.

These comparisons describe saved forecasts. They cannot establish predictive skill from a small, selected or repeated sample.
