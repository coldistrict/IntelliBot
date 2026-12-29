import json
import logging
from itertools import count
from threading import Barrier

import pytest
from pydantic import BaseModel, Field
from sqlalchemy import literal, select

import app.clients.llm_base as llm_base
from app.clients.llm_base import StructuredChatClient, _openai_strict_json_schema
from app.services.pipeline_models import RuleParseDraft


class NestedDraft(BaseModel):
    note: str | None = None


class StructuredDraft(BaseModel):
    title: str
    nested: NestedDraft


class FlexibleDraft(BaseModel):
    metadata: dict = Field(default_factory=dict)


def test_openai_strict_json_schema_normalizes_objects_recursively():
    schema = _openai_strict_json_schema(StructuredDraft.model_json_schema())

    assert schema["additionalProperties"] is False
    assert schema["required"] == ["title", "nested"]
    assert schema["$defs"]["NestedDraft"]["additionalProperties"] is False
    assert schema["$defs"]["NestedDraft"]["required"] == ["note"]
    assert "default" not in schema["$defs"]["NestedDraft"]["properties"]["note"]


def test_openai_strict_json_schema_rejects_free_form_objects():
    with pytest.raises(ValueError, match="free-form objects"):
        _openai_strict_json_schema(FlexibleDraft.model_json_schema())


def test_openai_strict_json_schema_normalizes_rule_parse_policy():
    schema = _openai_strict_json_schema(RuleParseDraft.model_json_schema())

    policy_schema = schema["$defs"]["DirectionalScoringPolicyDraft"]
    assert policy_schema["additionalProperties"] is False
    assert policy_schema["required"] == ["allowed_roles", "commentary_mode", "procedural_mode"]
    assert policy_schema["properties"]["commentary_mode"]["enum"] == [
        "none",
        "expert_only",
        "bounded",
    ]
    assert policy_schema["properties"]["procedural_mode"]["const"] == "uncertainty_only"


class SimpleDraft(BaseModel):
    value: str


def _client() -> StructuredChatClient:
    return StructuredChatClient(
        provider="openai",
        base_url="https://example.invalid/v1",
        api_key="test-key",
        model="test-model",
        timeout_seconds=1.0,
    )


def _chat_payload(draft: SimpleDraft) -> dict:
    return {
        "choices": [{"message": {"content": json.dumps(draft.model_dump(mode="json"))}}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5},
    }


def test_generate_structured_keeps_model_result_when_persistence_fails(
    session_factory, monkeypatch, caplog
):
    client = _client()
    monkeypatch.setattr(
        client, "_post_json", lambda path, payload: _chat_payload(SimpleDraft(value="ok"))
    )
    session = session_factory()
    monkeypatch.setattr(
        session, "commit", lambda: (_ for _ in ()).throw(RuntimeError("db down"))
    )

    with caplog.at_level(logging.ERROR):
        parsed = client.generate_structured(
            session=session,
            task_name="rule_parse",
            prompt_version="rule_parse_v1",
            system_prompt="s",
            user_prompt="u",
            schema_model=SimpleDraft,
        )

    assert parsed.value == "ok"
    assert "persisting its ledger/cache rows failed" in caplog.text
    # The rollback must leave the session usable for the rest of the stage.
    assert session.execute(select(literal(1))).scalar() == 1
    session.close()


def test_generate_structured_raises_provider_error_when_ledger_write_fails(
    session_factory, monkeypatch
):
    client = _client()
    monkeypatch.setattr(
        client,
        "_post_json",
        lambda path, payload: (_ for _ in ()).throw(ValueError("provider exploded")),
    )
    monkeypatch.setattr(
        llm_base,
        "record_model_call",
        lambda *args, **kwargs: (_ for _ in ()).throw(RuntimeError("ledger down")),
    )
    session = session_factory()

    with pytest.raises(ValueError, match="provider exploded"):
        client.generate_structured(
            session=session,
            task_name="rule_parse",
            prompt_version="rule_parse_v1",
            system_prompt="s",
            user_prompt="u",
            schema_model=SimpleDraft,
        )
    session.close()


def _samples(client: StructuredChatClient, session, **overrides) -> list[SimpleDraft]:
    return client.generate_samples(
        **{
            "session": session,
            "task_name": "blind_probability",
            "prompt_version": "v2",
            "system_prompt": "s",
            "user_prompt": "u",
            "schema_model": SimpleDraft,
            "count": 5,
            "reasoning_effort": "medium",
            **overrides,
        }
    )


def test_generate_samples_are_separate_reasoned_calls_with_their_own_cache(
    session_factory, monkeypatch
):
    client = _client()
    sent: list[dict] = []
    all_started = Barrier(5, timeout=5)

    def post(path, payload):
        all_started.wait()  # Breaks unless all five requests are in flight together.
        sent.append(payload)
        return _chat_payload(SimpleDraft(value=str(len(sent))))

    monkeypatch.setattr(client, "_post_json", post)
    with session_factory() as session:
        first = _samples(client, session)
        assert len(first) == len(sent) == 5
        assert all(item["reasoning_effort"] == "medium" for item in sent)
        assert all("temperature" not in item for item in sent)

        again = _samples(client, session)
        assert len(sent) == 5
        assert sorted(d.value for d in again) == sorted(d.value for d in first)


def test_generate_samples_keeps_successes_and_records_every_call(session_factory, monkeypatch):
    client = _client()
    order = count()

    def post(path, payload):
        if next(order) < 2:
            raise ValueError("provider hiccup")
        return _chat_payload(SimpleDraft(value="ok"))

    monkeypatch.setattr(client, "_post_json", post)
    recorded: list[dict] = []
    monkeypatch.setattr(
        llm_base, "record_model_call", lambda session, **kwargs: recorded.append(kwargs)
    )
    with session_factory() as session:
        assert len(_samples(client, session)) == 3
    modes = [item["result_mode"].value for item in recorded]
    assert sorted(modes) == ["failed", "failed", "model", "model", "model"]
    assert {item["prompt_version"] for item in recorded} == {"v2"}


def test_generate_structured_uses_low_reasoning_and_no_temperature(session_factory, monkeypatch):
    client = _client()
    sent: list[dict] = []

    def post(path, payload):
        sent.append(payload)
        return _chat_payload(SimpleDraft(value="ok"))

    monkeypatch.setattr(client, "_post_json", post)
    with session_factory() as session:
        client.generate_structured(
            session=session,
            task_name="rule_parse",
            prompt_version="rule_parse_v1",
            system_prompt="s",
            user_prompt="u",
            schema_model=SimpleDraft,
        )
    assert sent[0]["reasoning_effort"] == "low"
    assert "temperature" not in sent[0]
