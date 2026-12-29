# Blind model read

The headline estimate starts from the market midpoint when one is available. That makes a close match with the market unsurprising. The experimental blind read asks how a model would assess the question without receiving the quoted price.

## Inputs and limits

The [prompt builder](../native/crates/pipeline/src/blind.rs) takes the question, the resolution conditions, today's date and the period in which events count. It adds the scored facts with their stance, strength and source tier, and marks which are proof and which only [make one side more likely](SOURCE_POLICY.md#how-a-fact-gets-weight). Facts that were not scored follow as context. Each fact has the day of the event and of its source, if known.

The prompt builder accepts no market object. It leaves out the description of the market and every fact that mentions odds, betting or what traders expect, unless the question is about that. The model may use general knowledge and is told to ignore any odds that remain. Upstream sources can still reflect market sentiment. “Blind” describes the prompt design, without guaranteeing statistical independence.

The [final stage](../native/crates/pipeline/src/publish.rs) requests this separate estimate from OpenAI when configured. It sends the same prompt five times at once with medium reasoning effort and averages the answers, because a single answer varies from call to call. At least three must succeed. `OPENAI_MODEL` must accept `reasoning_effort`. It can run with an empty evidence list. The average is bounded between 0.001 and 0.999 and stored as `blind_p_hat`. Otherwise the value is absent.

The five calls cost money and count toward the run limits. They come after the headline forecast and summary, so reaching a limit here only drops the blind estimate.

## Reading the result

The blind estimate never feeds the headline probability, uncertainty or recommendation. Its failure alone leaves run quality unchanged. For eligible resolved markets, **Model, blind read** averages Brier scores where this estimate exists. Only the current version counts in that row. Estimates made with an older prompt or method appear as **Model, earlier blind read**, because the two averages are not comparable. Its sample may differ from the head-to-head sample. A gap on one question says little about forecasting skill.

[Tests for the prompt and failure handling](../native/crates/pipeline/src/tests/estimates.rs) · [Scoreboard rules](manual-analysis-strategy.md#scoring-resolved-markets)
