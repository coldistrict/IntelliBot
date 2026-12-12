import httpx
import pytest

from app.clients.polymarket_client import MarketFeedUnavailable, PolymarketClient


class StubPolymarketClient(PolymarketClient):
    def __init__(self, payload):
        super().__init__(enabled=True)
        self.payload = payload
        self.requests = []

    def _get_json(self, path: str, *, params=None):
        self.requests.append((path, params))
        return self.payload


def market(**overrides):
    return {
        "id": "fed-cut",
        "question": "Will the Fed cut rates?",
        "outcomes": '["Yes", "No"]',
        "outcomePrices": '["0.41", "0.59"]',
        "bestBid": "0.40",
        "bestAsk": "0.42",
        "endDate": "2038-06-30T17:30:00Z",
        "endDateIso": "2038-06-30",
        "active": "true",
        "closed": "false",
        "slug": "fed-cut",
        "events": [{"slug": "fed-decision", "title": "Fed decision", "featured": True}],
        **overrides,
    }


def test_discovers_markets_with_event_metadata_and_precise_expiry():
    client = StubPolymarketClient([market()])
    page = client.discover_markets(view="popular", limit=10)
    path, params = client.requests[0]
    assert path == "/markets"
    assert params["order"] == "volumeNum"
    assert params["closed"] == "false"
    assert page.next_offset is None
    (record,) = page.items
    assert record.polymarket_id == "fed-cut"
    assert record.title == "Will the Fed cut rates?"
    assert record.url == "https://polymarket.com/event/fed-decision/fed-cut"
    assert record.yes_bid == 0.40
    assert record.yes_ask == 0.42
    assert record.spread == 0.02
    assert record.event_title == "Fed decision"
    assert record.featured is True
    assert record.expiry_at.hour == 17


def test_search_discovery_flattens_event_markets():
    client = StubPolymarketClient(
        {
            "events": [
                {
                    "slug": "bitcoin-markets",
                    "title": "Bitcoin markets",
                    "category": "Crypto",
                    "new": True,
                    "markets": [
                        {
                            "id": "bitcoin-100k",
                            "question": "Will Bitcoin hit $100k?",
                            "outcomes": ["Yes", "No"],
                            "outcomePrices": ["0.34", "0.66"],
                            "active": True,
                        }
                    ],
                }
            ]
        }
    )

    records = client.discover_markets(query="bitcoin", limit=5).items

    assert client.requests[0] == (
        "/public-search",
        {"q": "bitcoin", "limit_per_type": 5, "events_status": "active"},
    )
    assert records[0].polymarket_id == "bitcoin-100k"
    assert records[0].category == "Crypto"
    assert records[0].is_new is True


def test_discovery_skips_non_binary_closed_and_expired_contracts_and_advances_raw_offset():
    client = StubPolymarketClient(
        [
            market(id="team", outcomes=["Team A", "Team B"]),
            market(id="done", closed=True),
            market(id="inactive", active=False),
            market(id="expired", endDate="2020-01-01T12:00:00Z"),
            market(id="current"),
            market(id="next"),
        ]
    )
    page = client.discover_markets(view="trending", limit=1, offset=10)
    assert client.requests[0][1]["order"] == "volume24hr"
    assert [record.polymarket_id for record in page.items] == ["current"]
    assert page.next_offset == 15


def test_outcome_prices_never_fill_missing_or_crossed_quotes():
    record = StubPolymarketClient(market(bestAsk=None)).get_market_by_id("fed-cut")
    assert record.yes_ask is None and record.no_bid is None
    assert record.no_ask == 0.6
    record = StubPolymarketClient(market(bestAsk=0.38)).get_market_by_id("fed-cut")
    assert record.yes_bid is None and record.no_ask is None
    record = StubPolymarketClient(market(closed=True, outcomePrices=[0.99, 0.01])).get_market_by_id(
        "fed-cut"
    )
    assert record.resolved_outcome is None


def test_protocol_v2_maps_reverse_order_to_yes_side():
    client = StubPolymarketClient(
        market(
            version="v2", outcomes=["No", "Yes"], positionIds=["18", "19"], oneDayPriceChange=0.1
        )
    )
    record = client.get_market_by_id("fed-cut")
    assert record.yes_token_id == "19"
    assert record.yes_bid == 0.58
    assert record.yes_ask == 0.6
    assert record.change_24h == -0.1


def test_feed_down_is_distinct_from_no_matches():
    with pytest.raises(MarketFeedUnavailable):
        StubPolymarketClient(None).discover_markets()
    with pytest.raises(MarketFeedUnavailable):
        StubPolymarketClient(None).discover_markets(query="test")
    assert StubPolymarketClient([]).discover_markets().items == []


def test_history_parses_the_data_api_series_and_deduplicates(monkeypatch):
    def history(url, path, *, params):
        assert path == "/prices-history"
        assert params == {"token_id": "123", "bucket_seconds": 3600, "interval": "1w"}
        return {
            "data": [
                {"timestamp": 120, "price": 0.6},
                {"timestamp": 60, "price": 0.4},
                {"timestamp": 60, "price": 0.5},
                {"timestamp": 200, "price": "NaN"},
                {"timestamp": 190, "price": 1.2},
                {"timestamp": 1e100, "price": 0.5},
            ]
        }

    client = PolymarketClient()
    monkeypatch.setattr(client, "_get_json_from", history)
    assert [p.price for p in client.get_price_history("123", interval="1w")] == [0.5, 0.6]


def test_search_discovery_deduplicates_market_and_event_matches():
    matching_market = {
        "id": "bitcoin-100k",
        "question": "Will Bitcoin hit $100k?",
        "outcomes": ["Yes", "No"],
        "outcomePrices": ["0.34", "0.66"],
        "active": True,
    }
    client = StubPolymarketClient(
        {
            "markets": [matching_market],
            "events": [
                {
                    "slug": "bitcoin-markets",
                    "title": "Bitcoin markets",
                    "markets": [matching_market],
                }
            ],
        }
    )

    records = client.discover_markets(query="bitcoin", limit=5).items

    assert [record.polymarket_id for record in records] == ["bitcoin-100k"]


@pytest.mark.parametrize("status", [502, 503, 504, 404, 429])
def test_public_reads_retry_only_transient_failures(monkeypatch, status):
    responses = [httpx.Response(status), httpx.Response(200, json=market())]
    monkeypatch.setattr(httpx.Client, "get", lambda *args, **kwargs: responses.pop(0))
    monkeypatch.setattr("app.clients.polymarket_client.sleep", lambda _: None)
    record = PolymarketClient().get_market_by_id("fed-cut")
    if status >= 500:
        assert record.title == market()["question"]
        assert not responses
    else:
        assert record is None
        assert len(responses) == 1


def test_partial_page_keeps_cursor_when_next_batch_fails(monkeypatch):
    client = PolymarketClient()
    # 40 eligible contracts in the first batch, remainder filtered.
    batches = iter([[market(id=str(i), closed=i >= 40) for i in range(100)], None])
    monkeypatch.setattr(client, "_get_json", lambda *args, **kwargs: next(batches))
    page = client.discover_markets(limit=70)
    assert len(page.items) == 40
    assert page.next_offset == 100


@pytest.mark.parametrize(
    ("prices", "expected"),
    [([0, 1], "no"), ([1, 0], "yes"), ([1, 1], None), ([0, 0], None), ([0.99, 0.01], None)],
)
def test_only_complementary_settlement_prices_resolve_a_closed_market(prices, expected):
    client = StubPolymarketClient(market(closed=True, outcomePrices=prices))
    assert client.get_market_by_id("fed-cut").resolved_outcome == expected
    assert client.get_market_by_id("different-id") is None
