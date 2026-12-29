from datetime import UTC, datetime, timedelta

import pytest
from sqlalchemy import select

from app.config.settings import Settings, get_settings
from app.models import AnalysisRequest, AnalysisRun, ExecutionEvent
from app.models.enums import (
    ExecutionResultModeEnum,
    InputTypeEnum,
    ModeEnum,
    RequestStatusEnum,
)
from app.services.analysis_execution import (
    RunBudgetExceeded,
    enforce_run_budget,
    execution_context,
    record_execution_event,
)
from app.services.analysis_progress import initial_progress_payload
from app.services.analysis_pipeline import AnalysisProcessor


def test_budget_exceeded_stops_with_partial_ledger(session_factory):
    settings = get_settings()
    original = settings.max_run_calls
    settings.max_run_calls = 0
    now = datetime.now(UTC)
    try:
        with session_factory() as session:
            request = AnalysisRequest(
                mode=ModeEnum.MANUAL,
                input_type=InputTypeEnum.CUSTOM_CLAIM,
                input_text="Will the event happen?",
                input_payload={},
                progress_json=initial_progress_payload(now),
                status=RequestStatusEnum.RUNNING,
                current_stage="rule_parse",
                started_at=now,
            )
            session.add(request)
            session.commit()
            with execution_context(request.id), pytest.raises(RunBudgetExceeded, match="call_limit"):
                enforce_run_budget(session, task_name="rule_parse")
            event = session.scalar(
                select(ExecutionEvent).where(ExecutionEvent.request_id == request.id)
            )
            assert event is not None
            assert event.event_kind == "budget_exceeded"
            assert event.error_class == "RunBudgetExceeded"
            assert event.detail_json["reason"] == "call_limit"
    finally:
        settings.max_run_calls = original


@pytest.mark.parametrize(
    ("calls", "cost_each", "tokens_each", "elapsed_seconds", "reason"),
    [
        (199, 0.001, 100, 60, None),
        (200, 0.001, 100, 60, "call_limit"),
        (10, 0.49, 100, 60, None),
        (10, 0.50, 100, 60, "cost_limit"),
        (10, 0.001, 50_000, 60, "token_limit"),
        (10, 0.001, 100, 590, None),
        (10, 0.001, 100, 600, "wall_time_limit"),
    ],
)
def test_default_run_limits_each_stop_a_run(
    session_factory, monkeypatch, calls, cost_each, tokens_each, elapsed_seconds, reason
):
    # Use the shipped defaults even when a local .env overrides them.
    for name in ("max_run_calls", "max_run_tokens", "max_run_cost_usd", "max_run_wall_seconds"):
        monkeypatch.setattr(get_settings(), name, Settings.model_fields[name].default)
    now = datetime.now(UTC)
    with session_factory() as session:
        request = AnalysisRequest(
            mode=ModeEnum.MANUAL,
            input_type=InputTypeEnum.CUSTOM_CLAIM,
            input_text="Will the event happen?",
            input_payload={},
            progress_json=initial_progress_payload(now),
            status=RequestStatusEnum.RUNNING,
            started_at=now - timedelta(seconds=elapsed_seconds),
        )
        session.add(request)
        session.commit()
        with execution_context(request.id):
            for _ in range(calls):
                record_execution_event(
                    session,
                    stage_key="fact_verification",
                    event_kind="model_call",
                    result_mode=ExecutionResultModeEnum.MODEL,
                    task_name="fact_verify",
                    prompt_tokens=tokens_each,
                    estimated_cost_usd=cost_each,
                )
            if reason is None:
                enforce_run_budget(session, task_name="final_brief")
            else:
                with pytest.raises(RunBudgetExceeded, match=reason):
                    enforce_run_budget(session, task_name="final_brief")


def test_degraded_pipeline_records_fallbacks_and_quality(client):
    response = client.post(
        "/api/analyses/manual",
        json={"custom_claim": "Will the Federal Reserve cut rates at its next meeting?"},
    )
    analysis_id = response.json()["request"]["id"]
    detail = client.get(f"/api/analyses/{analysis_id}").json()
    ledger = client.get(f"/api/analyses/{analysis_id}/ledger").json()

    assert detail["request"]["status"] == "complete"
    assert ledger["run_quality"] in {"warning", "invalid"}
    fallbacks = [call for call in ledger["calls"] if call["result_mode"] == "deterministic_fallback"]
    assert len(fallbacks) >= 4
    assert all(call["error_class"] for call in fallbacks)


def test_fred_lane_failure_degrades_loudly_without_stopping_pipeline(session_factory):
    class BrokenFredLane:
        name = "fred"

        def retrieve(self, _rule_parse):
            raise ValueError("malformed FRED response")

    now = datetime.now(UTC)
    with session_factory() as session:
        request = AnalysisRequest(
            mode=ModeEnum.MANUAL,
            input_type=InputTypeEnum.CUSTOM_CLAIM,
            input_text="Will the Federal Reserve cut rates at its next meeting?",
            input_payload={},
            progress_json=initial_progress_payload(now),
            status=RequestStatusEnum.QUEUED,
            current_stage="queued",
        )
        session.add(request)
        session.commit()
        request_id = request.id

    processor = AnalysisProcessor(
        session_factory=session_factory,
        enable_remote_calls=False,
        retrieval_lanes=[BrokenFredLane()],
    )
    processor.process_request(request_id)

    with session_factory() as session:
        request = session.get(AnalysisRequest, request_id)
        run = session.scalar(select(AnalysisRun).where(AnalysisRun.request_id == request_id))
        event = session.scalar(
            select(ExecutionEvent).where(
                ExecutionEvent.request_id == request_id,
                ExecutionEvent.provider == "fred",
            )
        )
        assert request is not None and request.status == RequestStatusEnum.COMPLETE
        assert run is not None and run.quality_state.value in {"warning", "invalid"}
        assert event is not None
        assert event.result_mode.value == "failed"
        assert event.error_class == "ValueError"
