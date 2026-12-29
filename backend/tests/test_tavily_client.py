from datetime import UTC, datetime

import httpx
import pytest

from app.clients.tavily_client import TavilyClient
from app.models.enums import SourceTierEnum


def test_paywalled_major_publications_are_classified_as_premium_news():
    assert TavilyClient._classify_source_tier("https://www.wsj.com/articles/example") == SourceTierEnum.PREMIUM_NEWS
    assert TavilyClient._classify_source_tier("https://www.nytimes.com/2026/04/09/example.html") == SourceTierEnum.PREMIUM_NEWS
    assert TavilyClient._classify_source_tier("https://www.ft.com/content/example") == SourceTierEnum.PREMIUM_NEWS


def test_reuters_remains_reputable_news():
    assert TavilyClient._classify_source_tier("https://www.reuters.com/world/us/example") == SourceTierEnum.REPUTABLE_NEWS


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("Tue, 11 Mar 2025 17:00:00 GMT", datetime(2025, 3, 11, 17, tzinfo=UTC)),
        ("2025-03-11T17:00:00Z", datetime(2025, 3, 11, 17, tzinfo=UTC)),
        ("2025-03-11", datetime(2025, 3, 11, tzinfo=UTC)),
        ("last week", None),
        ("", None),
        (None, None),
    ],
)
def test_published_dates_are_parsed_as_utc(value, expected):
    parsed = TavilyClient._parse_datetime(value)
    assert parsed == expected
    assert parsed is None or parsed.tzinfo is not None


def test_search_asks_for_published_dates(monkeypatch):
    sent = {}

    def post(self, url, *, json, headers):
        sent.update(json)
        result = {
            "url": "https://example.com/a",
            "content": "Body",
            "published_date": "Tue, 11 Mar 2025 17:00:00 GMT",
        }
        return httpx.Response(200, json={"results": [result]}, request=httpx.Request("POST", url))

    monkeypatch.setattr(httpx.Client, "post", post)
    client = TavilyClient()
    client.api_key = "test"
    (source,) = client.search(query="Fed decision")
    assert sent["include_published_date"] is True
    assert source.published_at == datetime(2025, 3, 11, 17, tzinfo=UTC)
