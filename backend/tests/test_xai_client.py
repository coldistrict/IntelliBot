from pydantic import BaseModel

from app.clients.xai_client import XAIResponsesClient


class SimpleDraft(BaseModel):
    value: str


def test_grok_uses_low_reasoning(session_factory, monkeypatch):
    client = XAIResponsesClient(
        base_url="https://example.invalid/v1", api_key="test-key", model="grok-test", timeout_seconds=1.0
    )
    sent: list[dict] = []

    def post(path, payload):
        sent.append(payload)
        return {"output_text": '{"value": "ok"}'}

    monkeypatch.setattr(client, "_post_json", post)
    with session_factory() as session:
        draft = client.generate_structured(
            session=session,
            task_name="evidence_adjudication",
            prompt_version="v1",
            system_prompt="s",
            user_prompt="u",
            schema_model=SimpleDraft,
        )
    assert draft.value == "ok"
    assert sent[0]["reasoning"] == {"effort": "low"}
