from __future__ import annotations

import json
import logging
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from time import perf_counter
from typing import Any, Generic, TypeVar

import httpx
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.services.model_cache import get_cached_response, hash_payload, store_cached_response
from app.models.enums import ExecutionResultModeEnum
from app.services.analysis_execution import enforce_run_budget, record_model_call
from app.services.parallel_calls import waiting_for_provider

SchemaT = TypeVar("SchemaT", bound=BaseModel)

logger = logging.getLogger("uvicorn.error").getChild("intellibot.llm_client")


def _openai_strict_json_schema(schema: dict[str, Any]) -> dict[str, Any]:
    def normalize(value: Any) -> Any:
        if isinstance(value, list):
            return [normalize(item) for item in value]
        if not isinstance(value, dict):
            return value

        normalized = {key: normalize(item) for key, item in value.items() if key != "default"}
        if normalized.get("type") == "object" or "properties" in normalized:
            properties = normalized.get("properties")
            additional_properties = normalized.get("additionalProperties")
            if additional_properties is not None and additional_properties is not False:
                raise ValueError("OpenAI strict JSON schemas do not support free-form objects.")
            normalized["additionalProperties"] = False
            if isinstance(properties, dict):
                normalized["required"] = list(properties)
        return normalized

    return normalize(schema)


@dataclass(frozen=True)
class _CallKey:
    task_name: str
    prompt_version: str
    input_hash: str


@dataclass(frozen=True)
class _Attempt(Generic[SchemaT]):
    seconds: float
    response_payload: dict[str, Any] | None
    parsed: SchemaT | None = None
    error: Exception | None = None


class StructuredChatClient:
    def __init__(
        self,
        *,
        provider: str,
        base_url: str,
        api_key: str | None,
        model: str,
        timeout_seconds: float,
        enabled: bool = True,
    ) -> None:
        self.provider = provider
        self.base_url = base_url.rstrip("/")
        self.api_key = api_key
        self.model = model
        self.timeout_seconds = timeout_seconds
        self.enabled = enabled

    @property
    def is_configured(self) -> bool:
        return self.enabled and bool(self.api_key) and bool(self.model)

    def generate_structured(
        self,
        *,
        session: Session,
        task_name: str,
        prompt_version: str,
        system_prompt: str,
        user_prompt: str,
        schema_model: type[SchemaT],
        reasoning_effort: str = "low",
    ) -> SchemaT:
        if not self.is_configured:
            raise RuntimeError(f"{self.provider} client is not configured.")

        schema = _openai_strict_json_schema(schema_model.model_json_schema())
        input_hash = hash_payload(
            {
                "system_prompt": system_prompt,
                "user_prompt": user_prompt,
                "schema_name": schema_model.__name__,
                "schema": schema,
            }
        )
        call = _CallKey(task_name, prompt_version, input_hash)
        cached = self._cached_result(session, call)
        if cached is not None:
            return schema_model.model_validate(cached)

        enforce_run_budget(session, task_name=task_name)

        payload = self._chat_payload(
            system_prompt, user_prompt, schema_model.__name__, schema, reasoning_effort
        )
        return self._save_attempt(session, call, self._attempt(payload, schema_model))

    def generate_samples(
        self,
        *,
        session: Session,
        task_name: str,
        prompt_version: str,
        system_prompt: str,
        user_prompt: str,
        schema_model: type[SchemaT],
        count: int,
        reasoning_effort: str,
    ) -> list[SchemaT]:
        """Ask one question several times at once and return the answers that succeeded.

        Each sample has its own cache entry and ledger row. The session is not
        thread-safe, so worker threads only make the HTTP requests.
        """
        if not self.is_configured:
            raise RuntimeError(f"{self.provider} client is not configured.")

        schema = _openai_strict_json_schema(schema_model.model_json_schema())
        payload = self._chat_payload(
            system_prompt, user_prompt, schema_model.__name__, schema, reasoning_effort
        )
        results: list[SchemaT] = []
        missing: list[_CallKey] = []
        for sample in range(count):
            call = _CallKey(
                task_name, prompt_version, hash_payload({**payload, "sample": sample})
            )
            cached = self._cached_result(session, call)
            if cached is None:
                missing.append(call)
            else:
                results.append(schema_model.model_validate(cached))
        if not missing:
            return results

        enforce_run_budget(session, task_name=task_name)
        with ThreadPoolExecutor(max_workers=len(missing)) as executor:
            attempts = list(
                executor.map(lambda _: self._attempt(payload, schema_model), missing)
            )
        for call, attempt in zip(missing, attempts, strict=True):
            try:
                results.append(self._save_attempt(session, call, attempt))
            except Exception as exc:
                logger.warning(
                    "One %s sample for %s failed (%s).",
                    self.provider,
                    task_name,
                    type(exc).__name__,
                )
        return results

    def _chat_payload(
        self,
        system_prompt: str,
        user_prompt: str,
        schema_name: str,
        schema: dict[str, Any],
        reasoning_effort: str,
    ) -> dict[str, Any]:
        # Reasoning models reject temperature, so it is never sent.
        return {
            "model": self.model,
            "reasoning_effort": reasoning_effort,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt},
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": schema_name, "strict": True, "schema": schema},
            },
        }

    def _attempt(
        self, payload: Mapping[str, Any], schema_model: type[SchemaT]
    ) -> _Attempt[SchemaT]:
        started_at = perf_counter()
        response_payload = None
        try:
            with waiting_for_provider():
                response_payload = self._post_json("/chat/completions", payload)
            content = self._extract_content(response_payload)
            parsed = schema_model.model_validate_json(content)
        except Exception as exc:
            return _Attempt(perf_counter() - started_at, response_payload, error=exc)
        return _Attempt(perf_counter() - started_at, response_payload, parsed=parsed)

    def _cached_result(self, session: Session, call: _CallKey) -> dict[str, Any] | None:
        cached = get_cached_response(
            session,
            provider=self.provider,
            model=self.model,
            task_name=call.task_name,
            prompt_version=call.prompt_version,
            input_hash=call.input_hash,
        )
        if cached is None:
            return None
        try:
            record_model_call(
                session,
                provider=self.provider,
                model=self.model,
                task_name=call.task_name,
                prompt_version=call.prompt_version,
                result_mode=ExecutionResultModeEnum.MODEL,
                started_at=perf_counter(),
                cache_hit=True,
            )
        except Exception:
            session.rollback()
            logger.exception(
                "Could not record cached %s call for %s in the ledger.",
                self.provider,
                call.task_name,
            )
        return cached

    def _save_attempt(
        self, session: Session, call: _CallKey, attempt: _Attempt[SchemaT]
    ) -> SchemaT:
        started_at = perf_counter() - attempt.seconds
        if attempt.parsed is None:
            error = attempt.error or RuntimeError("LLM call returned no result.")
            try:
                record_model_call(
                    session,
                    provider=self.provider,
                    model=self.model,
                    task_name=call.task_name,
                    prompt_version=call.prompt_version,
                    result_mode=ExecutionResultModeEnum.FAILED,
                    started_at=started_at,
                    error=error,
                    response_payload=attempt.response_payload,
                )
            except Exception:
                # Keep the original provider error as the stage outcome; a ledger
                # write failure must not replace it or poison the session.
                session.rollback()
                logger.exception(
                    "Could not record failed %s call for %s in the ledger.",
                    self.provider,
                    call.task_name,
                )
            raise error
        try:
            record_model_call(
                session,
                provider=self.provider,
                model=self.model,
                task_name=call.task_name,
                prompt_version=call.prompt_version,
                result_mode=ExecutionResultModeEnum.MODEL,
                started_at=started_at,
                response_payload=attempt.response_payload,
            )
            store_cached_response(
                session,
                provider=self.provider,
                model=self.model,
                task_name=call.task_name,
                prompt_version=call.prompt_version,
                input_hash=call.input_hash,
                output_json=attempt.parsed.model_dump(mode="json"),
            )
            session.commit()
        except Exception:
            # The model call itself succeeded; ledger/cache persistence is not a
            # reason to discard the result and degrade the stage to a heuristic.
            session.rollback()
            logger.exception(
                "%s call for %s succeeded but persisting its ledger/cache rows failed; "
                "continuing with the model result.",
                self.provider,
                call.task_name,
            )
        return attempt.parsed

    def _post_json(self, path: str, payload: Mapping[str, Any]) -> dict[str, Any]:
        headers = {
            "Authorization": f"Bearer {self.api_key}",
            "Content-Type": "application/json",
        }
        with httpx.Client(timeout=self.timeout_seconds) as client:
            response = client.post(f"{self.base_url}{path}", json=payload, headers=headers)
            response.raise_for_status()
            return response.json()

    @staticmethod
    def _extract_content(payload: Mapping[str, Any]) -> str:
        choices = payload.get("choices")
        if not isinstance(choices, list) or not choices:
            raise RuntimeError("LLM response did not include any choices.")

        message = choices[0].get("message", {})
        content = message.get("content")
        if isinstance(content, str):
            return content

        if isinstance(content, list):
            text_parts: list[str] = []
            for part in content:
                if isinstance(part, Mapping):
                    if isinstance(part.get("text"), str):
                        text_parts.append(part["text"])
                    elif part.get("type") == "output_text" and isinstance(part.get("text"), str):
                        text_parts.append(part["text"])
            if text_parts:
                return "".join(text_parts)

        if isinstance(message.get("parsed"), Mapping):
            return json.dumps(message["parsed"])

        raise RuntimeError("Unable to extract structured JSON content from LLM response.")
