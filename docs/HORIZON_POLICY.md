# Deadline and market reaction

The [scorer](../backend/app/services/analysis_pipeline.py) uses a heuristic uncertainty band around the Yes estimate. The band informs the recommendation. Its width is not a statistical guarantee.

## Deadline

The [deadline policy](../backend/app/services/deadline_policy.py) uses the parsed deadline, falling back to market expiry. It adds nothing if both are absent. Shorter horizons widen the band to reflect timing and resolution risk.

| Days remaining | Band | Extra uncertainty |
| --- | --- | ---: |
| Up to 7 | Event window | 0.06 |
| Over 7 through 45 | Near term | 0.03 |
| Over 45 through 180 | Medium term | 0.01 |
| Over 180 | Long horizon | 0.00 |

The report saves the estimate and bounds. The audit recomputes the horizon adjustment when viewed. A later view can fall into a different deadline band.

## Priced-in risk

The app checks whether market prices may already reflect the news. A social narrative labeled priced in sets high risk, and a crowded one sets medium risk. Otherwise the app uses available Polymarket Data API history. It requests both outcome tokens when available and compares two Yes prices, the last observation at or before the newest retained evidence timestamp and the latest one after it.

| Absolute price change | Risk |
| --- | --- |
| At least 5 percentage points | High |
| At least 2 but less than 5 points | Medium |
| Less than 2 points | Low |

Without observations on both sides, the fallback uses the age of the newest non-input source. Up to six hours means low risk, over six through 24 hours means medium, and older means high. A missing timestamp defaults to medium. The app can use the fetch time when the publication time is absent.

The timing comparison cannot prove what caused a price move. High risk blocks a [lean](EDGE_THESIS.md) even when a headline estimate differs from the quote.
