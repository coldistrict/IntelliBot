from datetime import datetime
from typing import Literal

from pydantic import BaseModel, Field

from app.schemas.common import ORMModel


class MarketResponse(ORMModel):
    id: int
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
    created_at: datetime
    updated_at: datetime


class MarketListResponse(BaseModel):
    items: list[MarketResponse]
    total: int


class ResearchEdgeSignalResponse(BaseModel):
    status: Literal["favorable", "no_favorable_setup", "analysis_needed"]
    side: Literal["yes", "no"] | None = None
    win_probability: float | None = None
    conservative_probability: float | None = None
    live_price: float | None = None
    edge_after_buffer: float | None = None
    confidence: str | None = None
    analysis_id: int | None = None
    analyzed_at: datetime | None = None
    reason: str


class PublicMarketResponse(BaseModel):
    polymarket_id: str
    title: str
    url: str | None = None
    rules_text: str | None = None
    description: str | None = None
    yes_bid: float | None = None
    yes_ask: float | None = None
    no_bid: float | None = None
    no_ask: float | None = None
    liquidity: float | None = None
    volume_24h: float | None = None
    spread: float | None = None
    expiry_at: datetime | None = None
    status: str | None = None
    category: str | None = None
    event_title: str | None = None
    event_slug: str | None = None
    image: str | None = None
    featured: bool = False
    is_new: bool = False
    yes_token_id: str | None = None
    change_24h: float | None = None
    cached_at: datetime | None = None
    research_edge_signal: ResearchEdgeSignalResponse


class PublicMarketListResponse(BaseModel):
    items: list[PublicMarketResponse]
    total: int
    has_more: bool = False
    next_offset: int | None = None


class MarketPricePointResponse(BaseModel):
    observed_at: datetime
    price: float


class MarketLinkCandidate(BaseModel):
    market_id: str
    title: str
    score: float
    margin: float
    reason_codes: list[str]
    confidence: str


class MarketLinkCandidatesRequest(BaseModel):
    custom_claim: str = Field(min_length=5, max_length=500)


class MarketLinkCandidatesResponse(BaseModel):
    candidates: list[MarketLinkCandidate]
    auto_link: bool
