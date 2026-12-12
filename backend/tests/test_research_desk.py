from datetime import UTC, datetime, timedelta
from time import perf_counter

import httpx
import pytest
from pydantic import SecretStr
from sqlalchemy import select

from app.api.routes.markets import get_polymarket_client
from app.clients.polymarket_client import (
    MarketFeedUnavailable,
    MarketSelectionError,
    PolymarketClient,
    PriceHistoryPoint,
)
from app.config.settings import Settings, get_settings
from app.main import app
from app.models import AnalysisRequest, ExecutionEvent, Market, MarketPricePoint
from app.models.enums import (
    ExecutionResultModeEnum,
    InputTypeEnum,
    ModeEnum,
    RequestStatusEnum,
    TemplateKey,
)
from app.services.analysis_dispatch import reset_request_to_queue
from app.services.analysis_execution import (
    RunBudgetExceeded,
    enforce_run_budget,
    estimate_cost,
    execution_context,
    record_model_call,
)
from app.services.analysis_pipeline import AnalysisProcessor
from app.services.analysis_progress import initial_progress_payload, mark_stage_failed
from app.services.analysis_scoring import logit
from app.services.market_matching import assess_market_match, rank_market_matches


def request_row(text, state=RequestStatusEnum.COMPLETE):
    return AnalysisRequest(
        mode=ModeEnum.MANUAL,
        input_type=InputTypeEnum.CUSTOM_CLAIM,
        input_text=text,
        input_payload={},
        progress_json=initial_progress_payload(),
        status=state,
        template_selected=TemplateKey.MACRO_POLICY,
        started_at=datetime.now(UTC),
    )


class Feed(PolymarketClient):
    def __init__(self):
        super().__init__()
        self.ids = []

    def get_market_by_id(self, market_id):
        self.ids.append(market_id)
        if market_id == "missing":
            return None
        return self._record_from_payload(
            {
                "id": market_id,
                "question": "Will the Fed cut by June 2027?",
                "outcomes": ["Yes", "No"],
                "bestBid": 0.7,
                "bestAsk": 0.72,
                "active": True,
            }
        )

    def get_price_history(self, token_id, *, interval="1w"):
        if token_id == "404":
            raise MarketFeedUnavailable("Price history is temporarily unavailable.")
        assert interval == "1d"
        return [PriceHistoryPoint(datetime.now(UTC), 0.65)]


def test_history_filters_before_pagination_and_treats_wildcards_literally(client, session_factory):
    with session_factory() as session:
        session.add_all(
            [
                request_row("Fed at 4%?"),
                request_row("FED cut?", RequestStatusEnum.FAILED),
                request_row("Other question"),
            ]
        )
        session.commit()
    page = client.get("/api/analyses?q=Fed&limit=1&offset=1&template=macro_policy").json()
    assert len(page["items"]) == 1 and page["total"] == 2
    assert page["status_counts"] == {"failed": 1, "complete": 1}
    page = client.get("/api/analyses?q=fed&state=failed").json()
    assert page["total"] == 1 and page["items"][0]["input_text"] == "FED cut?"
    assert page["status_counts"]["complete"] == 1
    assert client.get("/api/analyses", params={"q": "%"}).json()["total"] == 1


def test_history_endpoint_validates_inputs_and_distinguishes_outage(client):
    app.dependency_overrides[get_polymarket_client] = Feed
    assert client.get("/api/markets/history/123?interval=1d").json()[0]["price"] == 0.65
    assert client.get("/api/markets/history/123?interval=bad").status_code == 422
    assert client.get("/api/markets/history/abc").status_code == 422
    assert client.get("/api/markets/history/404").status_code == 502


def test_claim_opt_out_survives_dispatch(client, session_factory):
    with session_factory() as session:
        session.add(
            Market(polymarket_id="known", title="Will the Fed cut by June 2027?", status="active")
        )
        session.commit()
    payload = {"custom_claim": "Will the Fed cut by June 2027?", "skip_market_lookup": True}
    queued = client.post("/api/analyses/manual", json=payload).json()["request"]
    detail = client.get(f"/api/analyses/{queued['id']}").json()
    assert detail["request"]["status"] == "complete"
    assert detail["market"] is None
    assert (
        client.post(
            "/api/analyses/manual", json={**payload, "confirmed_polymarket_market_id": "known"}
        ).status_code
        == 422
    )
    assert client.post("/api/analyses/manual", json={"custom_claim": "     "}).status_code == 422
    assert (
        client.post(
            "/api/analyses/manual", json={"polymarket_url": "https://example.org/x"}
        ).status_code
        == 422
    )


def test_reruns_refresh_linked_market_and_fail_before_paid_steps_on_missing_id(session_factory):
    feed = Feed()
    processor = AnalysisProcessor(session_factory=session_factory, polymarket_client=feed)
    with session_factory() as session:
        market = Market(
            polymarket_id="known", title="Fed?", yes_bid=0.1, yes_ask=0.2, status="active"
        )
        session.add(market)
        session.flush()
        request = request_row("Fed?", RequestStatusEnum.RUNNING)
        request.market_id = market.id
        session.add(request)
        session.commit()
        refreshed = processor._resolve_market(session, request)
        assert feed.ids == ["known"]
        assert processor._market_prior(refreshed) == 0.71
        market.polymarket_id = "missing"
        session.commit()
        with pytest.raises(MarketSelectionError):
            processor._resolve_market(session, request)


def test_near_ties_and_threshold_or_date_changes_do_not_auto_link():
    first = Feed().get_market_by_id("1")
    second = Feed().get_market_by_id("2")
    assert not rank_market_matches(first.title, [first, second])[0][0].auto_link
    second.title = "Will the Fed cut by July 2027?"
    match, record = rank_market_matches(first.title, [second, first])[0]
    assert match.auto_link and record.polymarket_id == "1"
    assert not assess_market_match("Will the Fed cut by July 2027?", first).auto_link
    assert not assess_market_match("Will the Fed cut by 25 bps by June 2027?", first).auto_link
    first.title = "Will the Fed increase interest rates by 25 bps in January 2027?"
    assert not assess_market_match(first.title.replace("increase", "decrease"), first).auto_link
    assert logit(0) < -10 and logit(None) == 0


def test_connection_checks_return_only_status_and_model(client, monkeypatch):
    settings = get_settings()
    for field in ("openai_api_key", "xai_api_key", "tavily_api_key"):
        monkeypatch.setattr(settings, field, SecretStr("secret-for-test"))

    async def read(self, url, *, headers):
        assert headers["Authorization"] == "Bearer secret-for-test"
        if "openai.com" in url:
            return httpx.Response(401, json={"message": "secret-for-test"})
        if "x.ai" in url:
            return httpx.Response(200, json={"id": "resolved-alias"})
        return httpx.Response(429)

    monkeypatch.setattr(httpx.AsyncClient, "get", read)
    result = client.post("/api/providers/check")
    assert result.status_code == 200
    assert "secret-for-test" not in result.text
    assert [row["status"] for row in result.json()] == ["rejected", "accepted", "limited"]
    assert result.json()[1]["model"] == "resolved-alias"
    assert Settings(openai_monthly_budget_usd="").openai_monthly_budget_usd is None


def test_old_database_failure_is_sanitized_for_all_client_views(client, session_factory):
    with session_factory() as session:
        request = request_row("Failed run?", RequestStatusEnum.FAILED)
        request.error_message = "(psycopg.errors.UndefinedColumn) [parameters: some-secret]"
        mark_stage_failed(request, "rule_parse", request.error_message)
        session.add(request)
        session.commit()
        request_id = request.id
    for suffix in ("", f"/{request_id}", f"/{request_id}/progress"):
        response = client.get(f"/api/analyses{suffix}")
        assert response.status_code == 200
        assert "some-secret" not in response.text
        assert "database column" in response.text


def test_new_attempt_does_not_inherit_old_journal_or_ledger(client, session_factory):
    result = client.post("/api/analyses/manual", json={"custom_claim": "Will the event happen?"})
    request_id = result.json()["request"]["id"]
    with session_factory() as session:
        request = session.get(AnalysisRequest, request_id)
        reset_request_to_queue(request)
        session.commit()
    assert client.get(f"/api/analyses/{request_id}/journal").status_code == 409
    assert client.get(f"/api/analyses/{request_id}/ledger").json()["calls"] == []


def test_call_budget_ignores_cache_and_previous_attempts(monkeypatch, session_factory):
    monkeypatch.setattr(get_settings(), "max_run_calls", 1)
    with session_factory() as session:
        request = request_row("New attempt?", RequestStatusEnum.RUNNING)
        session.add(request)
        session.commit()
        with execution_context(request.id):

            def call(cached):
                return record_model_call(
                    session,
                    provider="openai",
                    model="test",
                    task_name="rule_parse",
                    prompt_version="v1",
                    result_mode=ExecutionResultModeEnum.MODEL,
                    started_at=perf_counter(),
                    cache_hit=cached,
                )

            older = call(False)
            older.created_at = datetime.now(UTC) - timedelta(days=1)
            call(True)
            session.commit()
            enforce_run_budget(session, task_name="rule_parse")
            call(False)
            with pytest.raises(RunBudgetExceeded):
                enforce_run_budget(session, task_name="rule_parse")
            assert len(session.scalars(select(ExecutionEvent)).all()) == 4


def test_usage_accounts_for_provider_billing_and_cached_input(monkeypatch):
    settings = get_settings()
    monkeypatch.setattr(settings, "openai_input_usd_per_million", 0.75)
    monkeypatch.setattr(settings, "openai_cached_usd_per_million", 0.075)
    monkeypatch.setattr(settings, "openai_output_usd_per_million", 4.5)
    payload = {"usage": {"prompt_tokens_details": {"cached_tokens": 500}}}
    assert estimate_cost("openai", 1000, 100, payload) == pytest.approx(0.0008625)
    assert estimate_cost("xai", 1000, 100, {}) == pytest.approx(0.0015)
    assert estimate_cost("xai", 200000, 100, {}) == pytest.approx(0.5005)
    assert estimate_cost("xai", 12, 5, {"usage": {"cost_in_usd_ticks": "90000000"}}) == 0.009


def test_price_imports_are_idempotent_across_database_sessions(session_factory, monkeypatch):
    feed = Feed()
    processor = AnalysisProcessor(session_factory=session_factory, polymarket_client=feed)
    when = datetime.now(UTC)
    points = [PriceHistoryPoint(when, 0.65)]
    monkeypatch.setattr(feed, "get_price_history", lambda _: points)
    with session_factory() as session:
        market = Market(polymarket_id="123", title="Event?", yes_token_id="1", no_token_id="2")
        session.add(market)
        session.flush()
        processor._refresh_price_history(session, market)
        session.commit()
        market_id = market.id
    with session_factory() as session:
        points.append(PriceHistoryPoint(when + timedelta(hours=1), 0.55))
        processor._refresh_price_history(session, session.get(Market, market_id))
        session.commit()
        stored = session.scalars(select(MarketPricePoint)).all()
        assert len(stored) == 4
        assert {p.outcome for p in stored} == {"yes", "no"}
