import json
from collections import Counter
from datetime import UTC, datetime
from hashlib import sha256
from threading import Barrier, Lock
from time import sleep

import httpx
import pytest
from sqlalchemy import delete, event, func, select

from app.clients.llm_base import StructuredChatClient
from app.clients.xai_client import XAIResponsesClient
from app.config.settings import get_settings
from app.models import (
    AnalysisRequest,
    AnalysisRun,
    ExecutionEvent,
    FactClaim,
    Factor,
    ModelResponseCache,
)
from app.models.enums import InputTypeEnum, ModeEnum, RequestStatusEnum, SourceTierEnum
from app.services import parallel_calls
from app.services.analysis_pipeline import AnalysisProcessor
from app.services.analysis_progress import initial_progress_payload
from app.services.parallel_calls import map_parallel, waiting_for_provider
from app.services.pipeline_models import SearchSourceDraft

CLIENT_OPTIONS = {"base_url": "https://example.invalid/v1", "api_key": "k", "timeout_seconds": 1.0}


class FakeProvider:
    """Answers from the prompt alone, so two runs can be compared call by call."""

    def __init__(self):
        self.lock = Lock()
        self.active = 0
        self.peak = 0

    def answer(self, schema_name: str, prompt: str) -> str:
        if schema_name in {"BlindProbabilityDraft", "BriefDraft", "RuleParseDraft"}:
            # The blind read already sends its samples together, so it is not counted here.
            raise RuntimeError(f"{schema_name} uses its offline fallback")
        with self.lock:
            self.active += 1
            self.peak = max(self.peak, self.active)
        seed = int(sha256(prompt.encode()).hexdigest(), 16)
        # Uneven delays make replies arrive out of order.
        sleep(0.002 + seed % 7 / 1000)
        with self.lock:
            self.active -= 1
        if schema_name == "FactExtractionResult":
            topic = prompt.split("source_title: ")[1].split("\n")[0]
            facts = [
                {
                    "normalized_fact": f"{topic}: officials gave reason {n} against a rate cut.",
                    "exact_quote": f"reason {n}",
                    "claim_type": "fact",
                    "directness": "direct",
                    "extracted_timestamp": None,
                }
                for n in range(5)
            ]
            return json.dumps({"facts": facts})
        if schema_name == "VerifiedFactDraft":
            return json.dumps(
                {"verifier_status": ["supported", "ambiguous"][seed % 2], "verifier_notes": None}
            )
        if schema_name == "EvidenceRoleDraft":
            return json.dumps({"evidence_role": ["outcome", "direct_contradiction"][seed % 2]})
        if schema_name == "EvidenceAdjudicationDraft":
            if seed % 5 == 0:
                raise httpx.ConnectError("provider down")
            return json.dumps(
                {
                    "stance": "no",
                    "strength": "medium",
                    "evidence_role": "direct_contradiction",
                    "used_in_scoring": True,
                    "relevance_score": 0.8,
                    "reliability_score": 0.9,
                    "directional_score": -(seed % 9) / 10,
                    "rationale": f"r{seed % 1000}",
                }
            )
        raise AssertionError(f"unexpected {schema_name}")

    def openai(self, _path, payload):
        name = payload["response_format"]["json_schema"]["name"]
        content = self.answer(name, "openai" + payload["messages"][1]["content"])
        return {"choices": [{"message": {"content": content}}]}

    def grok(self, _path, payload):
        name = payload["text"]["format"]["name"]
        return {"output_text": self.answer(name, "grok" + payload["input"][1]["content"])}


class StubSearch:
    is_configured = True

    def search(self, **_kwargs):
        return [
            SearchSourceDraft(
                url=f"https://www.federalreserve.gov/statement-{n}",
                title=f"Federal Reserve statement {n}",
                excerpt=(
                    f"Statement {n}: core inflation rose again, the Federal Reserve said. Officials "
                    "said strong inflation leaves no case to cut interest rates before June 2038."
                ),
                domain="federalreserve.gov",
                published_at=datetime.now(UTC),
                source_tier=SourceTierEnum.OFFICIAL_PRIMARY,
            )
            for n in range(4)
        ]


def _analyze(session_factory, monkeypatch, workers: int):
    monkeypatch.setattr(parallel_calls, "MAX_PARALLEL_MODEL_CALLS", workers)
    provider = FakeProvider()
    openai = StructuredChatClient(provider="openai", model="m", **CLIENT_OPTIONS)
    grok = XAIResponsesClient(model="g", **CLIENT_OPTIONS)
    monkeypatch.setattr(openai, "_post_json", provider.openai)
    monkeypatch.setattr(grok, "_post_json", provider.grok)
    processor = AnalysisProcessor(
        session_factory=session_factory,
        enable_remote_calls=False,
        openai_client=openai,
        xai_client=grok,
        tavily_client=StubSearch(),
    )
    with session_factory() as session:
        session.execute(delete(ModelResponseCache))
        request = AnalysisRequest(
            mode=ModeEnum.MANUAL,
            input_type=InputTypeEnum.CUSTOM_CLAIM,
            input_text="Will the Federal Reserve cut interest rates by June 2038?",
            input_payload={},
            progress_json=initial_progress_payload(),
            status=RequestStatusEnum.QUEUED,
        )
        session.add(request)
        session.commit()
        request_id = request.id
    processor.process_request(request_id)
    return request_id, provider


def _report(session_factory, request_id: int):
    with session_factory() as session:
        run = session.scalar(select(AnalysisRun).where(AnalysisRun.request_id == request_id))
        factors = session.execute(
            select(
                FactClaim.normalized_fact,
                FactClaim.verifier_status,
                FactClaim.evidence_role,
                Factor.stance,
                Factor.used_in_scoring,
                Factor.uniqueness_multiplier,
                Factor.rationale,
            )
            .join(Factor, Factor.fact_claim_id == FactClaim.id)
            .where(FactClaim.analysis_run_id == run.id)
            .order_by(Factor.id)
        ).all()
        ledger = Counter(
            session.execute(
                select(
                    ExecutionEvent.event_kind,
                    ExecutionEvent.provider,
                    ExecutionEvent.task_name,
                    ExecutionEvent.result_mode,
                    ExecutionEvent.analysis_run_id == run.id,
                ).where(ExecutionEvent.request_id == request_id)
            ).tuples()
        )
        headline = (run.p_hat, run.p_low, run.p_high, run.quality_state, run.final_summary)
        return headline, factors, ledger


def test_parallel_analysis_matches_one_call_at_a_time(session_factory, monkeypatch):
    in_use = Lock()
    overlaps: list[str] = []

    def before(_conn, _cursor, statement, *_args):
        if not in_use.acquire(blocking=False):
            overlaps.append(statement)
            return
        sleep(0.0002)
        in_use.release()

    event.listen(session_factory.kw["bind"], "before_cursor_execute", before)
    try:
        single_id, single = _analyze(session_factory, monkeypatch, 1)
        parallel_id, parallel = _analyze(session_factory, monkeypatch, 6)
    finally:
        event.remove(session_factory.kw["bind"], "before_cursor_execute", before)

    expected = _report(session_factory, single_id)
    assert _report(session_factory, parallel_id) == expected
    _, factors, ledger = expected
    assert len(factors) >= 20
    assert any(factor.used_in_scoring for factor in factors)
    # The comparison covers failed calls as well as successful ones.
    assert any(mode.value == "failed" for _, _, _, mode, _ in ledger)
    assert single.peak == 1
    assert 1 < parallel.peak <= 6
    assert overlaps == []


def test_run_limit_still_stops_a_parallel_run(session_factory, monkeypatch):
    monkeypatch.setattr(get_settings(), "max_run_calls", 30)

    request_id, _ = _analyze(session_factory, monkeypatch, 6)

    with session_factory() as session:
        request = session.get(AnalysisRequest, request_id)
        calls = session.scalar(
            select(func.count(ExecutionEvent.id)).where(
                ExecutionEvent.request_id == request_id,
                ExecutionEvent.event_kind == "model_call",
            )
        )
    assert request.status == RequestStatusEnum.FAILED
    assert "call_limit" in request.error_message
    # Only calls already in flight can go past the limit.
    assert 30 <= calls <= 35


def test_map_parallel_keeps_order_and_overlaps_only_while_waiting():
    together = Barrier(3, timeout=5)

    def work(item: int) -> int:
        with waiting_for_provider():
            together.wait()
            sleep((3 - item) / 200)
        return item * 10

    assert map_parallel(work, [0, 1, 2]) == [0, 10, 20]
    assert map_parallel(work, []) == []


def test_map_parallel_raises_the_first_error_and_skips_what_is_left():
    started: list[int] = []

    def work(item: int) -> None:
        started.append(item)
        if item == 0:
            raise ValueError("stop")
        with waiting_for_provider():
            sleep(0.01)

    with pytest.raises(ValueError, match="stop"):
        map_parallel(work, range(50))
    assert len(started) < 50
