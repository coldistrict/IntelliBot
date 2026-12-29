from datetime import UTC, datetime

import pytest
from sqlalchemy import select

from app.models import (
    AnalysisRequest,
    AnalysisRun,
    ExecutionEvent,
    FactClaim,
    Factor,
    Market,
    Recommendation,
    RuleParse,
    Source,
)
from app.models.enums import (
    ExecutionResultModeEnum,
    InputTypeEnum,
    ModeEnum,
    RequestStatusEnum,
    RunQualityEnum,
    SourceKindEnum,
    SourceTierEnum,
    StanceEnum,
    StrengthEnum,
)
from app.services.analysis_execution import RunBudgetExceeded, derive_quality
from app.services.analysis_pipeline import AnalysisProcessor, SourceContext
from app.services.analysis_progress import initial_progress_payload
from app.services.pipeline_models import (
    BLIND_PROMPT_VERSION,
    BlindProbabilityDraft,
    SearchSourceDraft,
)


class StubStructuredClient:
    is_configured = True

    def __init__(self, *answers: float, error: Exception | None = None):
        self.answers = answers
        self.error = error
        self.calls: list[dict] = []

    def generate_structured(self, **kwargs):
        # Every other pipeline task uses its deterministic fallback.
        self.calls.append(kwargs)
        raise RuntimeError("only the blind read is stubbed")

    def generate_samples(self, **kwargs):
        self.calls.append(kwargs)
        if self.error is not None:
            raise self.error
        return [BlindProbabilityDraft(p_yes=p_yes, rationale="r") for p_yes in self.answers]


class StubSearch:
    is_configured = True

    def search(self, **_kwargs):
        text = (
            "Core inflation rose again and remains sticky, the Federal Reserve said. "
            "Officials said strong inflation leaves no case to cut interest rates soon."
        )
        return [
            SearchSourceDraft(
                url="https://www.federalreserve.gov/statement",
                title="Federal Reserve statement on inflation",
                excerpt=text,
                domain="federalreserve.gov",
                published_at=datetime.now(UTC),
                source_tier=SourceTierEnum.OFFICIAL_PRIMARY,
                is_paywalled=False,
                metadata_json={},
            )
        ]


def _rule_parse() -> RuleParse:
    return RuleParse(
        question_text="Will the tariff take effect by September?",
        yes_condition="YES if the tariff is in force by Sep 30.",
        no_condition="NO otherwise.",
    )


def _evidence() -> tuple[list[SourceContext], list[FactClaim], list[Factor]]:
    source = Source(
        id=10,
        source_kind=SourceKindEnum.NEWS,
        source_tier=SourceTierEnum.OFFICIAL_PRIMARY,
    )
    fact = FactClaim(id=1, source_id=10, normalized_fact="The order was signed on July 1.")
    factor = Factor(
        fact_claim_id=1,
        stance=StanceEnum.YES,
        strength=StrengthEnum.STRONG,
        used_in_scoring=True,
    )
    return [SourceContext(source=source, possible_facts=[])], [fact], [factor]


def test_blind_estimate_prompt_is_market_free_and_returns_probability():
    processor = AnalysisProcessor(enable_remote_calls=False)
    stub = StubStructuredClient(0.6, 0.7, 0.7, 0.7, 0.9)
    processor.openai_client = stub
    source_contexts, facts, factors = _evidence()

    estimate = processor.blind_probability_estimate(
        object(), _rule_parse(), source_contexts, facts, factors
    )

    assert estimate == 0.72
    assert len(stub.calls) == 1
    prompt = stub.calls[0]["user_prompt"]
    assert "Never use market prices" in prompt
    assert "Will the tariff take effect by September?" in prompt
    assert "The order was signed on July 1." in prompt
    assert "source_tier=official_primary" in prompt
    assert stub.calls[0]["task_name"] == "blind_probability"
    assert stub.calls[0]["prompt_version"] == BLIND_PROMPT_VERSION
    assert stub.calls[0]["count"] == 5
    assert stub.calls[0]["reasoning_effort"] == "medium"


def test_blind_estimate_clamps_extreme_probabilities():
    processor = AnalysisProcessor(enable_remote_calls=False)
    processor.openai_client = StubStructuredClient(1.0, 1.0, 1.0, 1.0, 1.0)
    source_contexts, facts, factors = _evidence()

    estimate = processor.blind_probability_estimate(
        object(), _rule_parse(), source_contexts, facts, factors
    )

    assert estimate == 0.999


def test_blind_estimate_failure_returns_none():
    processor = AnalysisProcessor(enable_remote_calls=False)
    processor.openai_client = StubStructuredClient(error=RuntimeError("provider down"))
    source_contexts, facts, factors = _evidence()

    estimate = processor.blind_probability_estimate(
        object(), _rule_parse(), source_contexts, facts, factors
    )

    assert estimate is None


@pytest.mark.parametrize(
    ("answers", "expected"), [((0.2, 0.4, 0.6), 0.4), ((0.2, 0.4), None), ((), None)]
)
def test_blind_estimate_needs_three_of_five_answers(answers, expected):
    processor = AnalysisProcessor(enable_remote_calls=False)
    processor.openai_client = StubStructuredClient(*answers)
    source_contexts, facts, factors = _evidence()

    estimate = processor.blind_probability_estimate(
        object(), _rule_parse(), source_contexts, facts, factors
    )

    assert estimate == expected


def test_blind_read_never_changes_or_fails_the_headline_forecast(session_factory):
    def run(stub: StubStructuredClient) -> tuple[AnalysisRun, Recommendation]:
        processor = AnalysisProcessor(session_factory=session_factory, enable_remote_calls=False)
        processor.openai_client = stub
        processor.tavily_client = StubSearch()
        with session_factory() as session:
            market = session.scalar(select(Market)) or Market(
                polymarket_id="1",
                title="Will the Federal Reserve cut interest rates by June 2038?",
                yes_bid=0.4,
                yes_ask=0.42,
                no_bid=0.58,
                no_ask=0.6,
                status="active",
            )
            session.add(market)
            session.flush()
            request = AnalysisRequest(
                mode=ModeEnum.MANUAL,
                input_type=InputTypeEnum.CUSTOM_CLAIM,
                input_text=market.title,
                input_payload={},
                progress_json=initial_progress_payload(),
                status=RequestStatusEnum.QUEUED,
                market_id=market.id,
            )
            session.add(request)
            session.commit()
            request_id = request.id
        processor.process_request(request_id)
        with session_factory() as session:
            request = session.get(AnalysisRequest, request_id)
            assert request.status == RequestStatusEnum.COMPLETE, request.error_message
            result = session.scalar(select(AnalysisRun).where(AnalysisRun.request_id == request_id))
            recommendation = session.scalar(
                select(Recommendation).where(Recommendation.analysis_run_id == result.id)
            )
            session.expunge_all()
            return result, recommendation

    stubs = [
        StubStructuredClient(0.99, 0.99, 0.99, 0.99, 0.99),
        StubStructuredClient(0.01, 0.01, 0.01, 0.01, 0.01),
        StubStructuredClient(error=RuntimeError("provider down")),
        StubStructuredClient(error=RunBudgetExceeded("Run budget exceeded: wall_time_limit")),
    ]
    results = [run(stub) for stub in stubs]

    assert [result.blind_p_hat for result, _ in results] == [0.99, 0.01, None, None]
    headlines = {
        (
            result.p_hat,
            result.p_low,
            result.p_high,
            result.confidence_label,
            result.quality_state,
            recommendation.recommendation_label,
            recommendation.edge_yes,
            recommendation.edge_no,
        )
        for result, recommendation in results
    }
    assert len(headlines) == 1
    p_hat = next(iter(headlines))[0]
    # The evidence moved the forecast below the 41% market midpoint.
    assert p_hat is not None and p_hat < 0.41
    # Its calls come after every step the report depends on.
    assert all(stub.calls[-1]["task_name"] == "blind_probability" for stub in stubs)
    assert all(stub.calls[-2]["task_name"] == "final_brief" for stub in stubs)


def test_blind_estimate_skipped_without_configured_client():
    processor = AnalysisProcessor(enable_remote_calls=False)
    source_contexts, facts, factors = _evidence()

    estimate = processor.blind_probability_estimate(
        object(), _rule_parse(), source_contexts, facts, factors
    )

    assert estimate is None


def _event(task_name: str, result_mode: ExecutionResultModeEnum) -> ExecutionEvent:
    return ExecutionEvent(
        request_id=1,
        stage_key="probability_estimation",
        event_kind="model_call",
        task_name=task_name,
        result_mode=result_mode,
        cache_hit=False,
        attempt_count=1,
        latency_ms=1,
        prompt_tokens=0,
        completion_tokens=0,
        estimated_cost_usd=0.0,
        detail_json={},
        created_at=datetime.now(UTC),
    )


def test_failed_blind_probability_does_not_gate_run_quality():
    events = [
        _event("rule_parse", ExecutionResultModeEnum.MODEL),
        _event("blind_probability", ExecutionResultModeEnum.FAILED),
        _event("blind_probability", ExecutionResultModeEnum.DETERMINISTIC_FALLBACK),
    ]

    quality, reasons = derive_quality(events, has_directional_evidence=True)

    assert quality == RunQualityEnum.CLEAN
    assert reasons == []


def test_failed_core_task_still_gates_run_quality():
    events = [
        _event("rule_parse", ExecutionResultModeEnum.DETERMINISTIC_FALLBACK),
        _event("blind_probability", ExecutionResultModeEnum.MODEL),
    ]

    quality, reasons = derive_quality(events, has_directional_evidence=True)

    assert quality == RunQualityEnum.WARNING
    assert reasons == [{"code": "deterministic_fallback", "tasks": ["rule_parse"]}]
