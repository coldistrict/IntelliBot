import asyncio
from typing import Annotated, Literal
from urllib.parse import quote

import httpx
from pydantic import SecretStr

from fastapi import APIRouter, Depends

from app.config.settings import get_settings
from app.schemas.provider_status import (
    ProviderBillingResponse,
    ProviderCheck,
    ProviderStatusResponse,
)
from app.services.provider_billing import ProviderBillingService, get_provider_billing_service

router = APIRouter(prefix="/providers")


@router.get("/status", response_model=ProviderStatusResponse)
def provider_status() -> ProviderStatusResponse:
    settings = get_settings()

    return ProviderStatusResponse(
        openai_configured=settings.has_secret(settings.openai_api_key),
        grok_configured=settings.has_secret(settings.xai_api_key),
        search_configured=settings.has_secret(settings.tavily_api_key),
        fred_configured=settings.has_secret(settings.fred_api_key),
        premium_session_available=bool(
            settings.premium_session_state_path and settings.premium_session_state_path.is_file()
        ),
    )


@router.post("/check", response_model=list[ProviderCheck])
async def check_providers() -> list[ProviderCheck]:
    """Read metadata only on request. Never expose keys or upstream error bodies."""
    settings = get_settings()

    async def check(
        provider: Literal["openai", "grok", "search"],
        key: SecretStr | None,
        url: str,
        model: str | None = None,
    ) -> ProviderCheck:
        result = ProviderCheck(provider=provider, status="unavailable", model=model)
        if not key:
            result.status = "not_configured"
            return result
        if model:
            url = f"{url.rstrip('/')}/models/{quote(model, safe='')}"
        try:
            response = await client.get(
                url, headers={"Authorization": f"Bearer {key.get_secret_value()}"}
            )
            if response.status_code == 401:
                result.status = "rejected"
            elif response.status_code in {403, 429}:
                result.status = "limited"
            elif response.status_code == 404 and model:
                result.status = "model_missing"
            elif response.is_success:
                body = response.json()
                if isinstance(body, dict):
                    if model and isinstance(body.get("id"), str):
                        result.model = body["id"]
                        result.status = "accepted"
                    elif provider == "search" and ("account" in body or "key" in body):
                        result.status = "accepted"
        except (httpx.HTTPError, ValueError):
            pass
        return result

    async with httpx.AsyncClient(timeout=8.0) as client:
        return list(
            await asyncio.gather(
                check(
                    "openai",
                    settings.openai_api_key,
                    settings.openai_base_url,
                    settings.openai_model,
                ),
                check(
                    "grok", settings.xai_api_key, settings.xai_base_url, settings.xai_social_model
                ),
                check("search", settings.tavily_api_key, "https://api.tavily.com/usage"),
            )
        )


@router.get("/billing", response_model=ProviderBillingResponse)
def provider_billing(
    service: Annotated[ProviderBillingService, Depends(get_provider_billing_service)],
    refresh: bool = False,
) -> ProviderBillingResponse:
    return service.get_billing(refresh=refresh)
