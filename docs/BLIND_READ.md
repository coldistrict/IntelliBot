# Blind model read

The headline estimate starts from the market midpoint when one is available. That makes a close match with the market unsurprising. The experimental blind read asks how a model would assess the question without receiving the quoted price.

## Inputs and limits

The [prompt builder](../backend/app/services/analysis_pipeline.py) takes the question, resolution conditions, dates and scored facts with their stance, strength and source tier. It accepts no market object. The model may use general knowledge and receives an instruction to ignore odds in the text. Upstream sources can still mention prices or reflect market sentiment. “Blind” describes the prompt design, without guaranteeing statistical independence.

The [final stage](../backend/app/services/analysis_stage_briefing.py) requests this separate estimate from OpenAI when configured. It sends the same prompt five times at once with medium reasoning effort and averages the answers, because a single answer varies from call to call. At least three must succeed. `OPENAI_MODEL` must accept `reasoning_effort`. It can run with an empty evidence list. The average is bounded between 0.001 and 0.999 and stored as `blind_p_hat`. Otherwise the value is absent.

The five calls cost money and count toward the run limits. They come after the headline forecast and summary, so reaching a limit here only drops the blind estimate.

## Reading the result

The blind estimate never feeds the headline probability, uncertainty or recommendation. Its failure alone leaves run quality unchanged. For eligible resolved markets, **Model · blind read** averages Brier scores where this estimate exists. Only the current version counts in that row. Estimates made with an older prompt or method appear as **Model · earlier blind read**, because the two averages are not comparable. Its sample may differ from the head-to-head sample. A gap on one question says little about forecasting skill.

[Tests for the prompt and failure handling](../backend/tests/test_blind_probability.py) · [Scoreboard rules](manual-analysis-strategy.md#scoring-resolved-markets)
