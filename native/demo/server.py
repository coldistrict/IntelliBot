"""Invented markets, sources and model replies on 127.0.0.1, so that IntelliBot can be tried
without API keys or costs. `demo/run.sh` starts it together with the app.

IntelliBot does the research and the arithmetic itself. This only answers its requests.
POST /resolve ends the markets that have an outcome, so that the scoreboard has results.
"""

import json
import math
import re
import sys
import time
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from random import Random
from urllib.parse import parse_qs, unquote, urlparse

NOW = datetime.now(timezone.utc)
JUNE_30 = datetime(NOW.year + (NOW.month > 6), 6, 30, 23, 59, tzinfo=timezone.utc)

# Every source has an address, a title, one fact, the side it favors, how strong it is and what
# the two models say about it. A `.gov.` address counts as an official source, any other one as
# news. None of them exists.
MARKETS = [
    {
        "id": "9001", "question": "Will the Aurora Line open by June 30?", "topic": "Transport",
        "rules": "Resolves Yes if the Aurora Line carries passengers in regular service by June 30.",
        "bid": 0.53, "ask": 0.55, "climb": 0.13, "volume": 324_500, "liquidity": 86_200, "blind": 0.67, "outcome": True,
        "sources": [
            ("transit.aurora.gov.example/timetable", "Aurora Line timetable",
             "The Aurora Transit Authority scheduled the first passenger train of the Aurora Line for June 18.",
             "yes", "strong",
             "A date set by the operator, twelve days before the deadline.",
             "The timetable leaves room for a short delay."),
            ("harbornews.example/aurora-signals", "Signal fault delays the Aurora Line sign-off",
             "Inspectors found a signal fault on the Aurora Line and require another safety test before it can open.",
             "no", "medium",
             "A new safety test can move the opening.",
             "One fault has already cost time."),
        ],
        "summary": "The official timetable outweighs one open safety test. The first passenger train is scheduled "
                   "twelve days before the deadline, which leaves little room for a second fault.",
        "doubt": "Another failed safety test would use up the twelve spare days. The market counts only regular "
                 "passenger service, so a ceremony or a test ride does not help.",
    },
    {
        "id": "9002", "question": "Will Solis reach lunar orbit in June?", "topic": "Space",
        "rules": "Resolves Yes if the Solis probe is confirmed in lunar orbit by June 30.",
        "bid": 0.37, "ask": 0.39, "climb": -0.06, "volume": 211_300, "liquidity": 64_800, "blind": 0.35, "outcome": False,
        "sources": [
            ("orbitdaily.example/solis-tank", "Solis launch slips after tank leak",
             "Engineers replaced a leaking tank on the Solis probe and moved its launch to the last day of the window.",
             "no", "weak",
             "The launch lost all of its spare days.",
             "A later launch means a later arrival."),
        ],
        "summary": "A launch on the last possible day leaves no spare time to reach lunar orbit in June.",
        "doubt": "A launch on the new date would still allow an arrival in time.",
    },
    {
        "id": "9003", "question": "Will the Harbor Cup draw 20,000 fans?", "topic": "Sports",
        "rules": "Resolves Yes if the organizer reports at least 20,000 visitors by June 30.",
        "bid": 0.71, "ask": 0.73, "climb": 0.05, "volume": 148_900, "liquidity": 41_500, "blind": 0.7, "outcome": False,
        "sources": [
            ("tickets.harbor.gov.example/cup", "Harbor Cup ticket report",
             "The Harbor Cup has sold 19,100 of its 22,000 tickets three weeks ahead of the final.", "yes", "strong",
             "Sales are close to the mark with three weeks left.",
             "The organizer counts the tickets itself."),
        ],
        "summary": "Early ticket sales point to a crowd above 20,000.",
        "doubt": "Sold tickets are not visitors. Rain kept a fifth of ticket holders at home last year.",
    },
    {
        "id": "9004", "question": "Will North Bay add a second ferry?", "topic": "Transport",
        "rules": "Resolves Yes if North Bay runs a second ferry in regular service by June 30.",
        "bid": 0.45, "ask": 0.47, "climb": -0.03, "volume": 96_700, "liquidity": 28_400, "blind": 0.55, "outcome": True,
        "sources": [
            ("northbaypost.example/ferry", "North Bay council pays for a second ferry",
             "The North Bay council approved the money for a second ferry and hired its crew.", "yes", "medium",
             "The money and the crew are in place.",
             "A paid plan is more than a promise."),
        ],
        "summary": "The council has paid for the second ferry and hired a crew, so the plan is past the talking stage.",
        "doubt": "The ferry still has to be delivered, and the council named no delivery date.",
    },
    {
        "id": "9005", "question": "Will Cedar Ridge hit 100 MW in June?", "topic": "Energy",
        "rules": "Resolves Yes if the Cedar Ridge wind farm reports an output of 100 MW on any day by June 30.",
        "bid": 0.62, "ask": 0.64, "climb": 0.07, "volume": 73_200, "liquidity": 22_900, "blind": 0.66, "outcome": None,
        "sources": [
            ("grid.cedar.gov.example/output", "Cedar Ridge output report",
             "Cedar Ridge reached 94 MW with two of its thirty turbines still switched off.", "yes", "medium",
             "Two more turbines would close the gap.",
             "The record is only 6 MW short."),
        ],
        "summary": "The wind farm came within 6 MW of the mark without two of its turbines.",
        "doubt": "June is the calmest month of the year at Cedar Ridge.",
    },
]
resolved = False


def price(market: dict, hours_ago: float) -> float:
    """A line that wanders to the current price."""
    middle = (market["bid"] + market["ask"]) / 2
    waves = 0.012 * math.sin(hours_ago / 9) + 0.007 * math.sin(hours_ago / 3.7)
    noise = Random(f"{market['id']} {hours_ago:.2f}").uniform(-0.003, 0.003) if hours_ago else 0
    return min(max(middle - market["climb"] * min(hours_ago / 168, 2) + waves + noise, 0.02), 0.98)


def gamma(market: dict) -> dict:
    """A market as Polymarket's public feed describes it."""
    closed = resolved and market["outcome"] is not None
    yes = float(market["outcome"]) if closed else price(market, 0)
    slug = re.sub(r"\W+", "-", market["question"].lower()).strip("-")
    return {
        "id": market["id"], "question": market["question"], "slug": slug, "description": market["rules"],
        "active": True, "closed": closed, "closedTime": NOW.isoformat() if closed else None,
        "outcomes": ["Yes", "No"], "outcomePrices": [str(yes), str(1 - yes)],
        "clobTokenIds": [market["id"] + "1", market["id"] + "0"],
        "bestBid": market["bid"], "bestAsk": market["ask"], "oneDayPriceChange": round(yes - price(market, 24), 3),
        "volume24hr": market["volume"], "volumeNum": market["volume"] * 9, "liquidityNum": market["liquidity"],
        "endDate": JUNE_30.isoformat(), "createdAt": (NOW - timedelta(days=40)).isoformat(),
        "events": [{"slug": f"{slug}-event", "title": market["question"], "category": market["topic"]}],
    }


def history(token: str, interval: str, seconds: int) -> list:
    market = next((market for market in MARKETS if token.startswith(market["id"])), MARKETS[0])
    count = {"1d": 24, "1w": 168, "1m": 720}.get(interval, 960) * 3600 // seconds
    points = []
    for step in range(count + 1):
        value = price(market, step * seconds / 3600)
        value = value if token.endswith("1") else 1 - value
        points.append({"timestamp": int(NOW.timestamp()) - step * seconds, "price": round(value, 3)})
    return points


def search(query: str) -> list:
    market = next((market for market in MARKETS if market["question"] in query), None)
    published = (NOW - timedelta(hours=3)).isoformat()
    return [
        {"url": f"https://{url}", "title": title, "content": f"{title}. {fact}", "published_date": published, "score": 0.9}
        for url, title, fact, *_ in (market["sources"] if market else [])
    ]


def reply(task: str, prompt: str, model: int) -> dict:
    """What the first (0) or the second (1) model answers when `prompt` is about one of the markets."""
    market = next((market for market in MARKETS if market["question"] in prompt), None)
    question = market["question"] if market else re.search(r"^(?:question|input_text): (.*)$", prompt, re.M)[1]
    fact, side, strength, *reasons = next(
        (source for _, title, *source in (market["sources"] if market else [])
         if f"source_title: {title}\n" in prompt or f"fact: {source[0]}\n" in prompt),
        (None, "neutral", "weak", "It says nothing about the question.", "It is only background."))
    if task == "RuleParseDraft":
        return {
            "question_text": question, "search_query": question, "event": question, "entity_names": [], "action": "happen",
            "claim_family": "official_event", "template_detected": "official_event",
            "yes_condition": market["rules"] if market else question, "no_condition": "Anything else.",
            "deadline_text": "June 30", "deadline_utc": JUNE_30.isoformat(), "starts_utc": None, "timezone_text": "UTC",
            "resolution_definition": market["rules"] if market else None, "official_resolution_source": None,
            "directional_scoring_policy": {
                "allowed_roles": ["outcome", "direct_support", "direct_contradiction"],
                "commentary_mode": "none", "procedural_mode": "uncertainty_only",
            },
            "fallback_sources": [], "official_domains": [], "ambiguity_flags": [],
            "clarity_score": 0.95, "resolution_risk": 0.04, "suitable_for_auto": True,
        }
    role = {"yes": "direct_support", "no": "direct_contradiction"}.get(side, "background")
    return {
        "FactExtractionResult": {"facts": [] if fact is None else [
            {"normalized_fact": fact, "exact_quote": fact, "claim_type": "fact", "directness": "direct",
             "extracted_timestamp": None, "event_date": None}]},
        "VerifiedFactDraft": {"verifier_status": "supported", "verifier_notes": "The source says so in these words."},
        "EvidenceRoleDraft": {"evidence_role": role},
        "EvidenceAdjudicationDraft": {
            "stance": side, "strength": strength, "evidence_role": role, "used_in_scoring": side != "neutral",
            "relevance_score": 0.9, "reliability_score": 0.9,
            "directional_score": {"yes": 1, "no": -1}.get(side, 0) * {"strong": 0.8, "medium": 0.6, "weak": 0.22}[strength],
            "rationale": reasons[model],
        },
        "BriefDraft": {
            "final_summary": market["summary"] if market else "The demo has no sources for this question.",
            "why_wrong_summary": market["doubt"] if market else "The demo knows only its own five markets.",
        },
        "BlindProbabilityDraft": {"p_yes": market["blind"] if market else 0.5, "rationale": "An invented estimate."},
        "SocialIntelDraft": {
            "consensus_label": "unclear", "consensus_strength": "weak", "narrative_phase": "fresh",
            "summary": "The demo has no posts from X.", "key_themes": [], "trusted_accounts_count": 0,
            "broad_posts_sampled": 0, "trusted_posts": [],
        },
    }[task]


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_: object) -> None:
        pass

    def send(self, body: object, status: int = 200) -> None:
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def answer(self, task: str, prompt: str, model: int) -> str:
        time.sleep(0.4)  # Long enough to watch the stages of an analysis.
        return json.dumps(reply(task, prompt, model))

    def do_POST(self) -> None:
        global resolved
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)) or "{}")
        if self.path == "/resolve":
            resolved = True
            return self.send({"resolved": sum(market["outcome"] is not None for market in MARKETS)})
        if self.path == "/tavily/search":
            return self.send({"results": search(body["query"])})
        if self.path == "/openai/chat/completions":
            text = self.answer(body["response_format"]["json_schema"]["name"], body["messages"][-1]["content"], 0)
            usage = {"prompt_tokens": 900, "completion_tokens": 250, "total_tokens": 1150}
            return self.send({"choices": [{"message": {"content": text}}], "usage": usage})
        if self.path == "/xai/responses":
            text = self.answer(body["text"]["format"]["name"], body["input"][-1]["content"], 1)
            message = {"type": "message", "content": [{"type": "output_text", "text": text}]}
            return self.send({"output": [message], "usage": {"input_tokens": 900, "output_tokens": 250}})
        self.send({"error": "not part of the demo"}, 404)

    def do_GET(self) -> None:
        address = urlparse(self.path)
        query = {name: values[0] for name, values in parse_qs(address.query).items()}
        markets = [gamma(market) for market in MARKETS]
        is_open = [market for market in markets if not market["closed"]]
        if address.path == "/gamma/markets/keyset":
            until = query.get("end_date_max")
            return self.send({"markets": [m for m in is_open if not until or m["endDate"] <= until]})
        if address.path == "/gamma/public-search":
            words = set(re.findall(r"\w{4,}", query.get("q", "").lower()))
            found = [market for market in is_open if words & set(re.findall(r"\w{4,}", market["question"].lower()))]
            return self.send({"markets": found})
        if address.path == "/data/prices-history":
            return self.send({"data": history(query["token_id"], query["interval"], int(query["bucket_seconds"]))})
        name = unquote(address.path.rsplit("/", 1)[-1])
        found = [market for market in markets if name in (market["id"], market["slug"], f"{market['slug']}-event")]
        if address.path.startswith("/gamma/markets/") and found:
            return self.send(found[0])
        if address.path.startswith("/gamma/events/slug/") and found:
            return self.send({**found[0]["events"][0], "markets": found})
        self.send({"error": "not part of the demo"}, 404)


class Server(ThreadingHTTPServer):
    request_queue_size = 64  # The app sends several requests at once.


if __name__ == "__main__":
    Server(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
