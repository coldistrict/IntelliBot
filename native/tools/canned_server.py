"""Stands in for every service IntelliBot asks, on 127.0.0.1, with no key and no cost.

usage: python canned_server.py [port] [seed]

The same request always gets the same reply, in any order, so two programs can be compared.
Replies are invented but varied: some requests fail, and some replies are not valid. Point the
base URLs at /openai, /xai, /tavily, /fred, /gamma and /data. Used as an HTTP proxy it also
serves the web pages that search results name. GET /log returns the requests so far.
"""

import hashlib
import json
import random
import re
import sys
from datetime import UTC, datetime, timedelta
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Lock
from urllib.parse import parse_qs, urlparse

SITES = [
    "www.federalreserve.gov", "www.supremecourt.gov", "www.sec.gov", "www.reuters.com", "apnews.com",
    "www.nytimes.com", "www.wsj.com", "www.scotusblog.com", "www.brookings.edu", "example-blog.net",
    "news.example.com", "www.espn.com",
]
SUBJECTS = ["The Federal Reserve", "The court", "The company", "The agency", "The committee", "Spain", "The White House"]
VERBS = [
    "confirmed", "denied", "delayed", "approved", "rejected", "announced", "is expected to announce", "ruled on",
    "cut", "held", "raised", "postponed", "signed", "blocked", "completed", "suspended",
]
OBJECTS = [
    "the interest rate decision", "the filing", "the merger", "the peace agreement", "the executive order",
    "the launch", "the election result", "a preliminary injunction", "the final whistle score", "the plan",
]
TAILS = [
    "on Tuesday", "before the deadline", "after a second review", "by 25 basis points", "in a 7-2 decision",
    "according to officials", "despite earlier reports", "at its next meeting", "for the 3rd time in 2026",
    "while odds on Polymarket moved to 62%", "with no date set", "in the first quarter of 2027",
]


REAL: list[str] = []  # Sentences from saved research, if the caller has any.


def sentence(rng: random.Random, topic: str) -> str:
    if REAL and rng.random() < 0.8:
        return rng.choice(REAL)
    text = f"{rng.choice(SUBJECTS)} {rng.choice(VERBS)} {rng.choice(OBJECTS)} {rng.choice(TAILS)}"
    if topic and rng.random() < 0.5:
        text += f", which bears on {topic}"
    return text + "."


def words(text: str) -> str:
    """A few words of the question, so that replies are about it."""
    found = re.findall(r"[A-Za-z][A-Za-z-]{3,}", text)
    return " ".join(found[1:6])


def paragraph(rng: random.Random, topic: str, count: int = 4) -> str:
    return " ".join(sentence(rng, topic) for _ in range(count))


def recent(rng: random.Random) -> datetime:
    today = datetime.now(UTC).replace(hour=9, minute=0, second=0, microsecond=0)
    return today - timedelta(days=rng.choice([0, 1, 3, 9, 20, 45, 100, 400]), hours=rng.randrange(8))


def from_schema(rng: random.Random, schema: dict, root: dict) -> object:
    """Any value the JSON schema allows."""
    if "$ref" in schema:
        return from_schema(rng, root["$defs"][schema["$ref"].rsplit("/", 1)[-1]], root)
    if "anyOf" in schema:
        return from_schema(rng, rng.choice(schema["anyOf"]), root)
    if "const" in schema:
        return schema["const"]
    if "enum" in schema:
        return rng.choice(schema["enum"])
    match schema.get("type"):
        case "object":
            return {name: from_schema(rng, item, root) for name, item in schema["properties"].items()}
        case "array":
            return [from_schema(rng, schema["items"], root) for _ in range(rng.randrange(4))]
        case "number":
            low, high = schema.get("minimum", 0.0), schema.get("maximum", 1.0)
            return round(rng.uniform(low, high), rng.choice([1, 2, 3]))
        case "integer":
            return rng.randrange(40)
        case "boolean":
            return rng.random() < 0.6
        case "string":
            if schema.get("format") == "date-time":
                return recent(rng).isoformat().replace("+00:00", rng.choice(["Z", "+00:00", "-05:00"]))
            return sentence(rng, "")
    return None


def field(prompt: str, name: str) -> str:
    found = re.search(rf"^{name}: (.*)$", prompt, re.MULTILINE)
    return found.group(1) if found else ""


def model_answer(rng: random.Random, name: str, schema: dict, prompt: str) -> object:
    answer = from_schema(rng, schema, schema)
    question = field(prompt, "question") or field(prompt, "input_text") or field(prompt, "market_title")
    topic = words(question)
    if name == "RuleParseDraft":
        answer["question_text"] = question or "Will it happen?"
        answer["entity_names"] = re.findall(r"\b[A-Z][a-z]+\b", question)[1:4]
        answer["official_domains"] = rng.sample(["federalreserve.gov", "sec.gov", "supremecourt.gov"], rng.randrange(3))
        answer["yes_condition"] = f"YES if {topic} happens by the deadline."
        answer["no_condition"] = f"NO if {topic} does not happen by the deadline."
        if answer["deadline_utc"]:
            answer["deadline_utc"] = (recent(rng) + timedelta(days=rng.choice([5, 60, 300]))).isoformat()
    elif name == "FactExtractionResult":
        source = prompt.split("grounded_passages:")[-1]
        quotes = [part.strip() for part in re.findall(r"[A-Z][^.\n]{20,200}\.", source)]
        for fact in answer["facts"]:
            if quotes and rng.random() < 0.85:
                fact["exact_quote"] = rng.choice(quotes)
                fact["normalized_fact"] = fact["exact_quote"] if rng.random() < 0.5 else sentence(rng, topic)
    elif name == "BlindProbabilityDraft":
        answer["p_yes"] = round(rng.random(), 3)
    elif name == "SocialIntelDraft":
        for post in answer["trusted_posts"]:
            handle = rng.choice(["@federalreserve", "@Reuters", "@someone", "SCOTUSblog", "@AP"])
            post |= {
                "handle": handle, "display_name": handle.strip("@"),
                "post_url": f"https://x.com/{handle.strip('@')}/status/{rng.randrange(10**9)}",
                "post_summary": sentence(rng, topic), "possible_facts": [sentence(rng, topic) for _ in range(rng.randrange(3))],
                "trust_confidence": round(rng.random(), 2),
                "account_category": rng.choice(["official", "journalist", "expert", "news_org", "commentator", "anonymous"]),
                "trust_reason": rng.choice(["Verified official account.", "Domain expert at a university.", "Unknown account."]),
            }
        answer["trusted_accounts_count"] = len(answer["trusted_posts"])
    return answer


def usage(rng: random.Random, style: str) -> dict:
    given, written = rng.randrange(300, 4000), rng.randrange(20, 900)
    if style == "chat":
        cached = {"prompt_tokens_details": {"cached_tokens": rng.randrange(given)}} if rng.random() < 0.4 else {}
        return {"prompt_tokens": given, "completion_tokens": written, "total_tokens": given + written, **cached}
    ticks = {"cost_in_usd_ticks": rng.randrange(10**6, 10**9)} if rng.random() < 0.5 else {}
    return {"input_tokens": given, "output_tokens": written, "input_tokens_details": {"cached_tokens": 0}, **ticks}


def market(rng: random.Random, number: str, question: str, **more: object) -> dict:
    bid = round(rng.uniform(0.02, 0.95), 2)
    end = datetime.now(UTC).replace(hour=12, minute=0, second=0, microsecond=0) + timedelta(days=rng.choice([4, 40, 200]))
    slug = re.sub(r"\W+", "-", question.lower()).strip("-")
    outcomes = ["Yes", "No"] if rng.random() < 0.8 else ["No", "Yes"]
    return {
        "id": number, "question": question, "slug": slug, "active": True, "closed": False,
        "outcomes": json.dumps(outcomes), "outcomePrices": json.dumps([str(bid), str(round(1 - bid, 2))]),
        "clobTokenIds": json.dumps([f"{number}01", f"{number}02"]),
        "bestBid": bid, "bestAsk": round(min(bid + rng.choice([0.01, 0.02, 0.05]), 0.99), 2),
        "liquidityNum": rng.randrange(100, 10**6) / 10, "volume24hr": rng.randrange(10**6) / 100,
        "volumeNum": rng.randrange(10**8) / 100, "oneDayPriceChange": round(rng.uniform(-0.2, 0.2), 3),
        "endDate": end.isoformat().replace("+00:00", "Z"), "createdAt": "2026-06-01T10:00:00Z",
        "description": f'This market resolves to "Yes" if {words(question)} happens before the end date. '
                       "Otherwise it resolves to \"No\".",
        "resolutionSource": rng.choice(["", "https://www.federalreserve.gov/", "Official statements"]),
        "events": [{"slug": f"event-{number}", "title": f"Event: {words(question)}", "category": "Politics"}],
        **more,
    }


def page(rng: random.Random, url: str) -> tuple[int, str, str]:
    kind = rng.random()
    topic = words(urlparse(url).path.replace("-", " "))
    if kind < 0.15:
        return 404, "text/html", "<html><body>Not found</body></html>"
    if kind < 0.4:
        return 200, "text/plain; charset=utf-8", "\n\n".join(paragraph(rng, topic) for _ in range(5))
    body = "\n".join(f"<p>{escape(paragraph(rng, topic, 5))}</p>" for _ in range(rng.choice([1, 6, 9])))
    return 200, "text/html; charset=utf-8", (
        f"<!doctype html><html><head><title>{topic}</title></head><body>"
        f"<nav><a href='/'>Home</a> <a href='/news'>News</a></nav>"
        f"<article><h1>{topic}</h1>{body}</article>"
        f"<footer>Copyright 2026. All rights reserved.</footer></body></html>"
    )


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port: int = 0, seed: str = "1") -> None:
        super().__init__(("127.0.0.1", port), Handler)
        self.seed, self.log, self.lock = seed, [], Lock()


class Handler(BaseHTTPRequestHandler):
    server: Server

    def log_message(self, *_: object) -> None:
        pass

    def send(self, status: int, body: object, kind: str = "application/json") -> None:
        data = body.encode() if isinstance(body, str) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def rng(self, *parts: object) -> random.Random:
        text = json.dumps([self.server.seed, *parts], sort_keys=True)
        return random.Random(hashlib.sha256(text.encode()).digest())

    def note(self, **request: object) -> None:
        with self.server.lock:
            self.server.log.append(request)

    def do_POST(self) -> None:
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
        path = urlparse(self.path).path
        self.note(method="POST", path=path, body=body, key=bool(self.headers.get("Authorization")))
        rng = self.rng(path, body)
        if path == "/tavily/search":
            return self.send(*self.search(rng, body))
        if rng.random() < 0.04:
            return self.send(rng.choice([400, 429, 500]), {"error": {"message": "canned failure"}})
        if path == "/openai/chat/completions":
            shape = body["response_format"]["json_schema"]
            text = self.answer(rng, shape, body["messages"][-1]["content"])
            return self.send(200, {"choices": [{"message": {"content": text}}], "usage": usage(rng, "chat")})
        if path == "/xai/responses":
            text = self.answer(rng, body["text"]["format"], body["input"][-1]["content"])
            message = {"type": "message", "content": [{"type": "output_text", "text": text}]}
            return self.send(200, {"output": [{"type": "reasoning"}, message], "usage": usage(rng, "responses")})
        self.send(404, {"error": "unknown path"})

    @staticmethod
    def answer(rng: random.Random, shape: dict, prompt: str) -> str:
        if rng.random() < 0.03:
            return rng.choice(["", "not JSON", "{}", '{"p_yes": 7}'])
        return json.dumps(model_answer(rng, shape["name"], shape["schema"], prompt))

    @staticmethod
    def search(rng: random.Random, body: dict) -> tuple[int, dict]:
        if rng.random() < 0.08:
            return 503, {"error": "canned outage"}
        topic, results = words(body["query"]), []
        for site in rng.sample(SITES, rng.randrange(0, min(body["max_results"], 5) + 1)):
            slug = re.sub(r"\W+", "-", f"{topic} {rng.randrange(100)}".lower())
            published = recent(rng)
            results.append({
                "url": f"http://{site}/{slug}", "title": sentence(rng, topic).rstrip("."),
                "content": paragraph(rng, topic, rng.choice([1, 3, 8])), "score": round(rng.random(), 5),
                "published_date": rng.choice([
                    None, published.isoformat(), published.strftime("%a, %d %b %Y %H:%M:%S GMT"), "yesterday",
                ]),
            })
        return 200, {"results": results}

    def do_GET(self) -> None:
        address = urlparse(self.path)
        query = {name: values[0] for name, values in parse_qs(address.query).items()}
        path = address.path
        if path == "/log" and not address.netloc:
            with self.server.lock:
                return self.send(200, self.server.log)
        if address.netloc:
            self.note(method="GET", path=self.path, agent=self.headers.get("User-Agent"))
            status, kind, text = page(self.rng(self.path), self.path)
            return self.send(status, text, kind)
        query.pop("end_date_min", None)
        self.note(method="GET", path=path, query={**query, "api_key": "set"} if "api_key" in query else query)
        rng = self.rng(path, query)
        if path == "/fred/series/observations":
            values = [{"date": f"2026-{month:02}-01", "value": f"{rng.uniform(2, 6):.2f}"} for month in (11, 10, 9)]
            return self.send(200, {"observations": values})
        if path == "/data/prices-history":
            now = int(datetime.now(UTC).replace(minute=0, second=0, microsecond=0).timestamp())
            points = [{"timestamp": now - 3600 * n, "price": round(rng.uniform(0.2, 0.8), 3)} for n in range(30)]
            return self.send(200, {"data": points})
        if path.startswith("/gamma/markets/keyset"):
            batch = int(query.get("after_cursor", "batch0").removeprefix("batch"))
            rows = [market(rng, str(900 + 30 * batch + n), sentence(rng, "")) for n in range(30)]
            return self.send(200, {"markets": rows, "next_cursor": f"batch{batch + 1}" if batch < 2 else None})
        if path == "/gamma/public-search":
            text = query.get("q", "")
            rows = [market(rng, str(rng.randrange(1000, 9999)), title) for title in (
                [text] if rng.random() < 0.4 else []) + [f"{text} by 2028?", sentence(rng, words(text))]]
            return self.send(200, {"events": [{"slug": "found", "title": "Found", "markets": rows}]})
        if found := re.fullmatch(r"/gamma/markets/(\d+)", path):
            question = rng.choice([
                "Will the Fed cut rates by June 2027?", "Will Spain win the 2030 World Cup?",
                "Will the Supreme Court strike down the executive order?", "Will the merger close by March 2027?",
            ])
            return self.send(200, market(rng, found[1], question)) if found[1] != "404" else self.send(404, {})
        if found := re.fullmatch(r"/gamma/(markets|events)/slug/(.+)", path):
            if found[1] == "markets" and "event" in found[2]:
                return self.send(404, {})
            title = found[2].replace("-", " ").capitalize() + "?"
            if found[1] == "markets":
                return self.send(200, market(rng, "555", title))
            many = [market(rng, "556", title)] + ([market(rng, "557", title)] if "several" in found[2] else [])
            return self.send(200, {"slug": found[2], "title": title, "markets": many})
        self.send(404, {})


if __name__ == "__main__":
    server = Server(int(sys.argv[1]) if len(sys.argv) > 1 else 8765, sys.argv[2] if len(sys.argv) > 2 else "1")
    print(f"Canned services on http://127.0.0.1:{server.server_port}", flush=True)
    server.serve_forever()
