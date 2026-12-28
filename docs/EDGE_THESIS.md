# Reading price comparisons

IntelliBot answers three different questions. The labels make more sense when you know which price each one uses.

## Did the evidence change the forecast?

**Edge vs market** in a report is the difference in percentage points between the headline Yes estimate and the Yes midpoint at analysis time. Positive means the desk assigned a higher Yes probability. This number ignores the spread and uncertainty.

## Did the estimate clear the asking price?

For a linked market with both asks and a numeric band, the [recommendation](../backend/app/services/analysis_pipeline.py) uses a conservative estimate for each side.

| Side | Margin after the two-point buffer |
| --- | --- |
| Yes | `p_low − yes_ask − 0.02` |
| No | `(1 − p_high) − no_ask − 0.02` |

Without a linked market, both asks or a numeric band, the result is analysis only. Without supported facts, the app calls for more research. High [priced-in risk](HORIZON_POLICY.md) blocks a lean. Otherwise a positive margin can produce a lean. When neither side clears the buffer, the result is **No edge** or a request for more research at low confidence.

In the [train example](../README.md#intellibot), the Yes margin is `0.4818 − 0.55 − 0.02 = −0.0882`. The No margin is `1 − 0.7538 − 0.47 − 0.02 = −0.2438`. Neither clears zero.

## What do the market filters mean?

- [Higher chance](../frontend/components/markets/high-chance-return.ts) screens quotes using the midpoint, ask, stake and chosen thresholds. It requires a spread of at most five points and subtracts a 1% stake allowance from the potential profit. It can appear without any research.
- [Research edge](../backend/app/services/market_signals.py) rechecks the latest analysis against current quotes. It requires an active market, a recent lean (within 24 hours), medium or high confidence, a conservative probability above 50%, positive margin after the buffer and no high priced-in risk. A saved lean can fail this check as the price changes.

These are experimental filters. The [scoreboard simulation](manual-analysis-strategy.md#scoring-resolved-markets) uses the saved ask for a lean, independent of the current filter settings. Nothing is executed. The old automatic scan endpoint is retired and returns HTTP 410.
