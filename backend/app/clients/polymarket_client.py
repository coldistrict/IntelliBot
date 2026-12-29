from __future__ import annotations

import json
import math
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from time import sleep
from typing import Any, Literal
from urllib.parse import quote, urlparse

import httpx

from app.config.settings import get_settings

HttpQueryParams = dict[str, str | int | float | bool | None]


PriceInterval = Literal["1d", "1w", "1m", "max"]
BUCKET_SECONDS = {"1d": 600, "1w": 3600, "1m": 10800, "max": 43200}
# Markets ending sooner are mostly automatic crypto and sports contracts. They
# fill hundreds of rows with few Yes/No questions.
CLOSING_SOON_LEAD = timedelta(hours=48)
# Stop after the usual number of batches, but keep looking while the page is empty.
USUAL_DISCOVERY_BATCHES = 3
MAX_DISCOVERY_BATCHES = 6


class MarketSelectionError(ValueError):
    """User-facing errors when an explicit market cannot be analyzed."""


class MarketFeedUnavailable(Exception):
    """The public feed could not be read. An empty result is a separate case."""


@dataclass
class ResolvedMarketRecord:
    polymarket_id: str
    title: str
    url: str | None
    rules_text: str | None
    description: str | None
    yes_bid: float | None
    yes_ask: float | None
    no_bid: float | None
    no_ask: float | None
    liquidity: float | None
    volume_24h: float | None
    spread: float | None
    expiry_at: datetime | None
    status: str | None
    volume: float | None = None
    created_at: datetime | None = None
    category: str | None = None
    event_title: str | None = None
    event_slug: str | None = None
    image: str | None = None
    featured: bool = False
    is_new: bool = False
    change_24h: float | None = None
    closed: bool = False
    resolved_outcome: str | None = None
    closed_time: datetime | None = None
    yes_token_id: str | None = None
    no_token_id: str | None = None


@dataclass(frozen=True)
class PriceHistoryPoint:
    observed_at: datetime
    price: float


@dataclass(frozen=True)
class MarketPage:
    items: list[ResolvedMarketRecord]
    next_cursor: str | None = None


class PolymarketClient:
    def __init__(self, *, enabled: bool = True) -> None:
        settings = get_settings()
        self.base_url = settings.polymarket_gamma_base_url.rstrip("/")
        self.data_base_url = settings.polymarket_data_base_url.rstrip("/")
        self.enabled = enabled

    def get_market_by_id(self, market_id: str) -> ResolvedMarketRecord | None:
        if not self.enabled:
            return None
        record = self._fetch_market(f"/markets/{quote(market_id, safe='')}")
        return record if record and record.polymarket_id == market_id else None

    def get_market_by_url(self, url: str) -> ResolvedMarketRecord | None:
        if not self.enabled:
            return None
        slug = self._slug_from_url(url)
        if not slug:
            return None
        record = self._fetch_market(f"/markets/slug/{quote(slug, safe='')}")
        if record is not None:
            return record
        event = self._get_json(f"/events/slug/{quote(slug, safe='')}")
        if not isinstance(event, dict):
            return None
        choices = self._records_from_search_payload({"events": [event]}, limit=2)
        if len(choices) > 1:
            raise MarketSelectionError("This event has several markets. Select one in Markets or use its ID.")
        return choices[0] if choices else None

    def search_markets_for_claim(self, query: str, *, limit: int = 8) -> list[ResolvedMarketRecord]:
        if not self.enabled or not query.strip():
            return []
        payload = self._get_json(
            "/public-search",
            params={"q": query, "limit_per_type": limit, "events_status": "active"},
        )
        if payload is None:
            return []

        return self._records_from_search_payload(payload, limit=limit)

    def get_price_history(
        self, token_id: str, *, interval: PriceInterval = "1m"
    ) -> list[PriceHistoryPoint]:
        if not self.enabled or not token_id:
            return []
        # Each range fits within one 10,000-row Data API page, including the terminal tick.
        payload = self._get_json_from(
            self.data_base_url,
            "/prices-history",
            params={
                "token_id": token_id,
                "interval": interval,
                "bucket_seconds": BUCKET_SECONDS[interval],
            },
        )
        if not isinstance(payload, dict) or not isinstance(payload.get("data"), list):
            raise MarketFeedUnavailable("Price history is temporarily unavailable.")
        points: dict[datetime, float] = {}
        for row in payload["data"]:
            if not isinstance(row, dict):
                continue
            timestamp = self._coerce_float(row.get("timestamp"))
            price = self._coerce_float(row.get("price"))
            if timestamp is None or price is None or not 0 <= price <= 1:
                continue
            try:
                points[datetime.fromtimestamp(timestamp, tz=UTC)] = price
            except (ValueError, OSError, OverflowError):
                continue
        return [PriceHistoryPoint(at, points[at]) for at in sorted(points)]

    def discover_markets(
        self,
        *,
        query: str | None = None,
        view: str = "popular",
        limit: int = 25,
        cursor: str | None = None,
    ) -> MarketPage:
        if not self.enabled:
            return MarketPage([])
        if query and query.strip():
            payload = self._get_json(
                "/public-search",
                params={"q": query.strip(), "limit_per_type": limit, "events_status": "active"},
            )
            if not isinstance(payload, dict):
                raise MarketFeedUnavailable("Polymarket search is temporarily unavailable.")
            return MarketPage(self._records_from_search_payload(payload, limit=limit))

        order_by_view = {
            "popular": "volumeNum",
            "trending": "volume24hr",
            "liquidity": "liquidityNum",
            "closing_soon": "endDate",
            "newest": "createdAt",
        }
        # Page markets directly. Paging events then trimming children loses markets.
        # A page can end inside a Gamma batch, so our cursor is the number of raw
        # rows already used in that batch, a dot, then the Gamma cursor that loads it.
        batch_size = min(100, max(25, limit * 2))
        records: list[ResolvedMarketRecord] = []
        seen: set[str] = set()
        end_date_min = datetime.now(UTC)
        if view == "closing_soon":
            end_date_min += CLOSING_SOON_LEAD
        used, _, batch_cursor = (cursor or "").partition(".")
        start = int(used or 0)
        for batch in range(MAX_DISCOVERY_BATCHES):
            if records and batch >= USUAL_DISCOVERY_BATCHES:
                break
            params: HttpQueryParams = {
                "closed": "false",
                "limit": batch_size,
                "order": order_by_view[view],
                "ascending": str(view == "closing_soon").lower(),
                "end_date_min": end_date_min.isoformat(),
            }
            if batch_cursor:
                params["after_cursor"] = batch_cursor
            payload = self._get_json("/markets/keyset", params=params)
            rows = payload.get("markets") if isinstance(payload, dict) else None
            if not isinstance(payload, dict) or not isinstance(rows, list):
                if records:
                    return MarketPage(records, f"{start}.{batch_cursor}")
                raise MarketFeedUnavailable("Polymarket is temporarily unavailable.")
            next_batch = self._coerce_string(payload.get("next_cursor"))
            for position, row in enumerate(rows[start:], start=start + 1):
                if not isinstance(row, dict) or not self._is_binary(row):
                    continue
                self._append_live_record(records, seen, self._record_from_payload(row))
                if len(records) == limit:
                    if position < len(rows):
                        return MarketPage(records, f"{position}.{batch_cursor}")
                    return MarketPage(records, f"0.{next_batch}" if next_batch else None)
            if not next_batch:
                return MarketPage(records)
            start, batch_cursor = 0, next_batch
        return MarketPage(records, f"{start}.{batch_cursor}")

    def _is_binary(self, row: dict[str, Any]) -> bool:
        labels = self._coerce_json_list(row.get("outcomes"))
        return sorted(label.strip().lower() for label in labels) == ["no", "yes"]

    def _records_from_search_payload(
        self,
        payload: Any,
        *,
        limit: int,
    ) -> list[ResolvedMarketRecord]:
        candidates: list[ResolvedMarketRecord] = []
        seen_market_ids: set[str] = set()

        for market_payload in (payload.get("markets") or []) if isinstance(payload, dict) else []:
            if not isinstance(market_payload, dict) or not self._is_binary(market_payload):
                continue
            record = self._record_from_payload(market_payload)
            self._append_live_record(candidates, seen_market_ids, record)

        for event_payload in (payload.get("events") or []) if isinstance(payload, dict) else []:
            if not isinstance(event_payload, dict):
                continue
            event_slug = event_payload.get("slug")
            event_title = event_payload.get("title")
            event_category = self._coerce_string(event_payload.get("category"))
            event_image = self._coerce_string(
                event_payload.get("image") or event_payload.get("icon")
            )
            markets = event_payload.get("markets")
            if not isinstance(markets, list):
                continue
            for market_payload in markets:
                if not isinstance(market_payload, dict) or not self._is_binary(market_payload):
                    continue
                record = self._record_from_payload(
                    market_payload,
                    event_slug=str(event_slug) if event_slug else None,
                    event_title=str(event_title) if event_title else None,
                    event_category=event_category,
                    event_image=event_image,
                    event_featured=bool(event_payload.get("featured")),
                    event_new=bool(event_payload.get("new")),
                )
                self._append_live_record(candidates, seen_market_ids, record)

        return candidates[:limit]

    def _fetch_market(self, path: str) -> ResolvedMarketRecord | None:
        payload = self._get_json(path)
        if not isinstance(payload, dict) or not self._is_binary(payload):
            return None
        return self._record_from_payload(payload)

    def _get_json(self, path: str, *, params: HttpQueryParams | None = None) -> Any | None:
        return self._get_json_from(self.base_url, path, params=params)

    @staticmethod
    def _get_json_from(
        base_url: str,
        path: str,
        *,
        params: HttpQueryParams | None = None,
    ) -> Any | None:
        # Only public reads are retried. Respect rate limits and permanent errors.
        with httpx.Client(timeout=8.0) as client:
            for attempt in range(2):
                try:
                    response = client.get(f"{base_url}{path}", params=params)
                    if response.status_code not in {408, 500, 502, 503, 504}:
                        return response.json() if response.is_success else None
                except (httpx.TimeoutException, httpx.NetworkError, httpx.RemoteProtocolError):
                    pass
                except (httpx.HTTPError, ValueError):
                    return None
                if not attempt:
                    sleep(0.25)
        return None

    def _record_from_payload(
        self,
        payload: dict[str, Any],
        *,
        event_slug: str | None = None,
        event_title: str | None = None,
        event_category: str | None = None,
        event_image: str | None = None,
        event_featured: bool = False,
        event_new: bool = False,
    ) -> ResolvedMarketRecord:
        outcomes = self._coerce_json_list(payload.get("outcomes"))
        outcome_prices = self._coerce_json_list(payload.get("outcomePrices"))
        id_field = "positionIds" if payload.get("version") == "v2" else "clobTokenIds"
        token_ids = self._coerce_json_list(payload.get(id_field))
        yes_price, no_price = self._resolve_binary_prices(outcomes, outcome_prices)
        yes_token_id, no_token_id = self._resolve_binary_tokens(outcomes, token_ids)
        best_bid = self._coerce_float(payload.get("bestBid"))
        best_ask = self._coerce_float(payload.get("bestAsk"))
        if best_bid is not None and not 0 < best_bid < 1:
            best_bid = None
        if best_ask is not None and not 0 < best_ask < 1:
            best_ask = None
        if best_ask is not None and best_bid is not None and best_bid > best_ask:
            best_bid = best_ask = None
        # bestBid, bestAsk and price changes describe the first outcome.
        inverse = bool(outcomes) and outcomes[0].strip().lower() == "no"
        change = self._coerce_float(payload.get("oneDayPriceChange"))

        def complement(price: float | None) -> float | None:
            return round(1 - price, 8) if price is not None else None

        if inverse:
            best_bid, best_ask = complement(best_ask), complement(best_bid)
            change = -change if change is not None else None
        events = payload.get("events")
        if isinstance(events, list) and events and isinstance(events[0], dict):
            event = events[0]
            event_slug = event_slug or self._coerce_string(event.get("slug"))
            event_title = event_title or self._coerce_string(event.get("title"))
            event_category = event_category or self._coerce_string(event.get("category"))
            event_image = event_image or self._coerce_string(event.get("image"))
            event_featured = event_featured or self._coerce_bool(event.get("featured"))
        slug = self._coerce_string(payload.get("slug"))
        path = event_slug or slug
        if event_slug and slug and event_slug != slug:
            path = f"{event_slug}/{slug}"
        closed = self._coerce_bool(payload.get("closed"))
        active = self._coerce_bool(payload.get("active"))
        status = "closed" if closed else "active" if active else None
        category = event_category or self._coerce_string(payload.get("category"))
        image = self._coerce_string(payload.get("image") or payload.get("icon")) or event_image

        description = payload.get("description")

        return ResolvedMarketRecord(
            polymarket_id=str(payload.get("id") or ""),
            title=payload.get("question") or "Untitled Polymarket market",
            url=f"https://polymarket.com/event/{path}" if path else None,
            rules_text=payload.get("resolutionSource"),
            description=description,
            yes_bid=best_bid,
            yes_ask=best_ask,
            no_bid=complement(best_ask),
            no_ask=complement(best_bid),
            change_24h=change,
            liquidity=self._coerce_float(payload.get("liquidityNum") or payload.get("liquidity")),
            volume_24h=self._coerce_float(
                payload.get("volume24hr")
                or payload.get("volume24hrClob")
                or payload.get("volume_24hr")
            ),
            spread=self._resolve_spread(best_bid, best_ask),
            expiry_at=self._coerce_datetime(payload.get("endDate") or payload.get("endDateIso")),
            status=status,
            volume=self._coerce_float(payload.get("volumeNum") or payload.get("volume")),
            created_at=self._coerce_datetime(
                payload.get("createdAt") or payload.get("creationDate")
            ),
            category=category,
            event_title=event_title,
            event_slug=event_slug,
            image=image,
            featured=event_featured or self._coerce_bool(payload.get("featured")),
            is_new=event_new or self._coerce_bool(payload.get("new")),
            closed=closed,
            resolved_outcome=self._derive_resolved_outcome(
                closed=closed,
                uma_resolution_status=self._coerce_string(payload.get("umaResolutionStatus")),
                yes_price=yes_price,
                no_price=no_price,
            ),
            closed_time=self._coerce_datetime(
                payload.get("closedTime") or payload.get("umaEndDate")
            ),
            yes_token_id=yes_token_id,
            no_token_id=no_token_id,
        )

    @staticmethod
    def _slug_from_url(url: str) -> str | None:
        parsed = urlparse(url)
        path_parts = [part for part in parsed.path.split("/") if part]
        return path_parts[-1] if path_parts else None

    @staticmethod
    def _coerce_json_list(value: object) -> list[str]:
        if isinstance(value, list):
            return [str(item) for item in value]
        if isinstance(value, str):
            try:
                parsed = json.loads(value)
            except json.JSONDecodeError:
                return [part.strip() for part in value.split(",") if part.strip()]
            if isinstance(parsed, list):
                return [str(item) for item in parsed]
        return []

    @staticmethod
    def _coerce_string(value: object) -> str | None:
        return str(value).strip() if value is not None and str(value).strip() else None

    @staticmethod
    def _resolve_binary_tokens(
        outcomes: list[str], token_ids: list[str]
    ) -> tuple[str | None, str | None]:
        mapped = {outcome.strip().lower(): token for outcome, token in zip(outcomes, token_ids)}
        return mapped.get("yes"), mapped.get("no")

    @staticmethod
    def _coerce_bool(value: object) -> bool:
        if isinstance(value, bool):
            return value
        if isinstance(value, str):
            return value.strip().lower() in {"1", "true", "yes"}
        if isinstance(value, (int, float)):
            return value != 0
        return False

    @staticmethod
    def _resolve_spread(best_bid: float | None, best_ask: float | None) -> float | None:
        if best_bid is None or best_ask is None:
            return None
        return round(max(best_ask - best_bid, 0.0), 6)

    @staticmethod
    def _append_live_record(
        records: list[ResolvedMarketRecord],
        seen_market_ids: set[str],
        record: ResolvedMarketRecord,
    ) -> None:
        if not record.polymarket_id or record.status != "active":
            return
        if record.expiry_at is not None and record.expiry_at <= datetime.now(UTC):
            return
        if record.polymarket_id in seen_market_ids:
            return
        records.append(record)
        seen_market_ids.add(record.polymarket_id)

    @staticmethod
    def _derive_resolved_outcome(
        *,
        closed: bool,
        uma_resolution_status: str | None,
        yes_price: float | None,
        no_price: float | None,
    ) -> str | None:
        if not closed or yes_price is None:
            return None
        if uma_resolution_status is not None and uma_resolution_status.strip().lower() not in {
            "resolved",
            "",
        }:
            return None
        if (yes_price, no_price) == (1, 0):
            return "yes"
        if (yes_price, no_price) == (0, 1):
            return "no"
        return None

    @staticmethod
    def _resolve_binary_prices(
        outcomes: list[str], prices: list[str]
    ) -> tuple[float | None, float | None]:
        if len(outcomes) < 2 or len(prices) < 2:
            return (None, None)
        lookup = {
            outcome.strip().lower(): PolymarketClient._coerce_float(price)
            for outcome, price in zip(outcomes, prices, strict=False)
        }
        yes_price = lookup.get("yes")
        no_price = lookup.get("no")
        return yes_price, no_price

    @staticmethod
    def _coerce_float(value: object) -> float | None:
        if value is None or value == "":
            return None
        if isinstance(value, bool):
            return None
        if not isinstance(value, (int, float, str)):
            return None
        try:
            number = float(value)
            return number if math.isfinite(number) else None
        except (TypeError, ValueError):
            return None

    @staticmethod
    def _coerce_datetime(value: object) -> datetime | None:
        if not value or not isinstance(value, str):
            return None
        try:
            parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
            return parsed if parsed.tzinfo else parsed.replace(tzinfo=UTC)
        except ValueError:
            return None
