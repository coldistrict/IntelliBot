"""Run the same analyses with the Python app and with Rust and compare everything they did.

usage: python native/tools/compare_runs.py [--seed TEXT] [--rounds N] [--keep]

Both get an empty database and their own canned server with the same replies. Compared are the
stored rows, the answers for the screens and every request sent to a provider. Needs a local
PostgreSQL where you may create databases (PGHOST and PGPORT). No key and no cost.

Evidence calls run one at a time here. With several at once, even Python differs from itself:
timing decides which call meets a limit or finds another's saved reply.
"""

import argparse
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from datetime import UTC, datetime
from pathlib import Path
from threading import Thread

from canned_server import REAL, Server
from compare_reads import ROOT, differences

CASES = [
    {"custom_claim": "Will the Fed cut interest rates by June 2027?", "template_requested": "macro_policy"},
    {"custom_claim": "Will the Supreme Court strike down the birthright citizenship executive order by June 30, 2027?"},
    {"custom_claim": "Will Spain win the 2030 World Cup?", "skip_market_lookup": True},
    {"polymarket_market_id": "321"},
    {"polymarket_market_id": "404"},
    {"polymarket_url": "https://polymarket.com/event/will-the-merger-close-by-march"},
    {"polymarket_url": "https://polymarket.com/event/event-with-several-markets"},
    {"polymarket_url": "https://polymarket.com/event/event-single-market"},
    {"custom_claim": "Will Apple announce a foldable iPhone before 2028?", "include_premium": True},
    {"custom_claim": "Will the ceasefire hold?", "include_live_x_intelligence": False, "deadline_text": "31 March 2027"},
    {"custom_claim": "Will US CPI inflation be above 3% in January 2027?", "confirmed_polymarket_market_id": "77"},
    {"custom_claim": "Bitcoin narrative stays strong through 2027", "template_requested": "narrative_manual"},
    {"custom_claim": "Will the company file for an IPO by Q2 2027?", "template_requested": "official_event"},
    {"custom_claim": "Will a judge block the tariff order?", "template_requested": "legal_case"},
]
TABLES = [
    "analysis_requests", "markets", "rule_parses", "analysis_runs", "sources", "documents", "passages", "fact_claims",
    "factors", "social_intel_summaries", "recommendations", "snapshots", "published_forecasts", "market_price_points",
    "execution_events", "model_response_caches",
]
UNORDERED = {"execution_events", "model_response_caches"}  # Parallel calls finish in any order.
CLOCK = {"latency_ms", "elapsed_seconds"}  # Never equal, even between two runs of one program.
START = datetime.now(UTC)


def environment(server: Server, database: str, limits: dict[str, str]) -> dict[str, str]:
    base = f"http://127.0.0.1:{server.server_port}"
    user = os.environ.get("PGUSER", os.environ["USER"])
    host, port = os.environ.get("PGHOST", "/tmp"), os.environ.get("PGPORT", "5432")
    return {
        "DATABASE_URL": f"postgresql+psycopg://{user}@localhost/{database}?host={host}&port={port}",
        "OPENAI_API_KEY": "canned", "XAI_API_KEY": "canned", "TAVILY_API_KEY": "canned", "FRED_API_KEY": "canned",
        "OPENAI_ADMIN_API_KEY": "", "XAI_MANAGEMENT_API_KEY": "",
        "OPENAI_BASE_URL": f"{base}/openai", "XAI_BASE_URL": f"{base}/xai", "TAVILY_BASE_URL": f"{base}/tavily",
        "FRED_BASE_URL": f"{base}/fred", "POLYMARKET_GAMMA_BASE_URL": f"{base}/gamma",
        "POLYMARKET_DATA_BASE_URL": f"{base}/data", "OUTCOME_REFRESH_ENABLED": "false",
        # The canned server refuses https pages, so nothing reaches the internet.
        "HTTP_PROXY": base, "http_proxy": base, "HTTPS_PROXY": base, "https_proxy": base, "NO_PROXY": "127.0.0.1", "no_proxy": "127.0.0.1", **limits,
    }


def python_worker(parallel: bool) -> None:
    """The Python app behind the same lines of text as `intellibot-call`."""
    from app.clients.tavily_client import TavilyClient
    from app.main import app
    from app.services import parallel_calls
    from fastapi.testclient import TestClient

    if not parallel:
        parallel_calls.MAX_PARALLEL_MODEL_CALLS = 1
    created = TavilyClient.__init__

    def with_canned_address(client: TavilyClient, **options: bool) -> None:
        created(client, **options)
        client.base_url = os.environ["TAVILY_BASE_URL"]

    TavilyClient.__init__ = with_canned_address  # type: ignore[method-assign]
    client = TestClient(app, raise_server_exceptions=False)
    for line in sys.stdin:
        method, text = line.split(" ", 1)
        part, params = method.split(".")[1], json.loads(text)
        if part == "create":
            reply = client.post("/api/analyses/manual", json=params)
        elif part == "rerun":
            reply = client.post(f"/api/analyses/{params['id']}/rerun")
        else:
            reply = client.get(f"/api/analyses/{params['id']}" + ("" if part == "get" else f"/{part}"))
        print(json.dumps({"ok" if reply.is_success else "error": reply.json()}), flush=True)


class Program:
    """One of the two programs, working on its own database and canned server."""

    def __init__(self, name: str, command: list[str], env: dict[str, str], log: Path) -> None:
        self.name = name
        self.process = subprocess.Popen(
            command, env={**os.environ, **env}, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=log.open("w"), text=True,
        )

    def ask(self, method: str, params: dict) -> dict:
        assert self.process.stdin and self.process.stdout
        self.process.stdin.write(f"{method} {json.dumps(params)}\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        answer = json.loads(line) if line else {"error": "it stopped"}
        if "ok" not in answer:
            raise SystemExit(f"{self.name} could not answer {method} {params}: {answer}")
        return answer["ok"]


def analyze(program: Program, method: str, params: dict) -> int:
    answer = program.ask(method, params)
    number = answer["request"]["id"]
    for _ in range(1200):
        if program.ask("analyses.progress", {"id": number})["request"]["status"] in ("complete", "failed"):
            time.sleep(0.05)  # The worker releases the request just after its last save.
            return number
        time.sleep(0.05)
    raise SystemExit(f"{program.name} did not finish analysis {number}.")


def scrub(value: object, key: str = "", documents: dict[int, int] | None = None) -> object:
    """Hide what may differ: the clock, how a time writes its zone, and skipped document numbers.

    Python saves a document and deletes it again if it is irrelevant, which uses up a number.
    Rust decides first. So documents are numbered here in the order they appear.
    """
    documents = {} if documents is None else documents
    if isinstance(value, dict):
        found = {name: scrub(item, name, documents) for name, item in value.items() if name not in CLOCK}
        for name in ("document_id", "id" if "extractor" in value else ""):
            if isinstance(value.get(name), int):
                found[name] = documents.setdefault(value[name], len(documents))
        return found
    if isinstance(value, list):
        return [scrub(item, key, documents) for item in value]
    if isinstance(value, str) and value[:3] == "202" and "T" in value:
        try:
            made = datetime.fromisoformat(value)
        except ValueError:
            return value
        made = made.replace(tzinfo=made.tzinfo or UTC)
        return "now" if made >= START else made.astimezone(UTC).isoformat()
    if isinstance(value, float) and key == "days_remaining":
        return round(value, 1)
    if isinstance(value, float) and key == "cost_usd":
        return round(value, 12)  # The database adds these in any order.
    return value


def query(database: str, sql: str) -> list:
    """The first column of every row."""
    command = ["psql", "-d", database, "-Atc", f"SELECT coalesce(json_agg(x), '[]') FROM ({sql}) t(x)"]
    return json.loads(subprocess.run(command, capture_output=True, text=True, check=True).stdout)


def rows(database: str, table: str) -> list:
    found = scrub(query(database, f"SELECT t FROM {table} t ORDER BY id"))
    if table in UNORDERED:
        found = sorted(({**row, "id": 0} for row in found), key=lambda row: json.dumps(row, sort_keys=True))
    return found


def ledger_in_order(answer: dict) -> dict:
    calls = [{**call, "id": 0} for call in answer.get("calls", [])]
    return {**answer, "calls": sorted(calls, key=lambda call: json.dumps(call, sort_keys=True))}


def only_in(items: list, others: list) -> list:
    """What is left of `items` after taking away `others`, in the order it happened."""
    left = Counter(json.dumps(item, sort_keys=True) for item in others)
    found = []
    for item in items:
        text = json.dumps(item, sort_keys=True)
        left[text] -= 1
        if left[text] < 0:
            found.append(item)
    return found


def first_difference(python: list, rust: list) -> tuple[str, str]:
    """The first request on each side, from just before the place where they part."""
    one, other = (json.dumps(items[0]) if items else "nothing" for items in (python, rust))
    start = max(len(os.path.commonprefix([one, other])) - 150, 0)
    return f"Python …{one[start:start + 500]}", f"Rust   …{other[start:start + 500]}"


def main() -> int:
    options = argparse.ArgumentParser()
    options.add_argument("--seed", default="1")
    options.add_argument("--rounds", type=int, default=1, help="try this many seeds")
    options.add_argument("--keep", action="store_true", help="keep both databases")
    options.add_argument("--limit", action="append", default=[], metavar="NAME=VALUE", help="such as MAX_RUN_CALLS=20")
    options.add_argument("--no-keys", action="store_true", help="leave every key blank, so only fixed rules decide")
    options.add_argument("--texts", metavar="DATABASE", help="ask questions and use source texts saved in this database")
    options.add_argument("--check-tool", action="store_true", help="compare Python with itself")
    options.add_argument("--parallel", action="store_true", help="run evidence calls six at a time, as the apps do")
    options.add_argument("--worker", action="store_true", help=argparse.SUPPRESS)
    chosen = options.parse_args()
    if chosen.worker:
        python_worker(chosen.parallel)
        return 0
    if chosen.rounds > 1:  # One process per seed, because the Python app keeps its settings.
        arguments = [argument for limit in chosen.limit for argument in ("--limit", limit)]
        arguments += ["--texts", chosen.texts] if chosen.texts else []
        seeds = [f"{chosen.seed}-{number}" for number in range(chosen.rounds)]
        flags = [f"--{name}" for name in ("check-tool", "parallel", "no-keys") if getattr(chosen, name.replace("-", "_"))]
        run = [sys.executable, __file__, *arguments, *flags]
        with ThreadPoolExecutor(2) as two:
            return max(two.map(lambda seed: subprocess.run([*run, "--seed", seed]).returncode, seeds))

    cases = CASES
    if chosen.texts:
        claims = query(chosen.texts, "SELECT DISTINCT input_text FROM analysis_requests WHERE input_type = 'custom_claim'")
        titles = query(chosen.texts, "SELECT DISTINCT title FROM markets")
        cases = [{"custom_claim": text} for text in sorted({*claims, *titles}) if 5 <= len(text.strip()) <= 500]
        random.Random(chosen.seed).shuffle(cases)
        cases = cases[:16]
        for text in query(chosen.texts, "SELECT DISTINCT content_text FROM documents"):
            REAL.extend(part.strip() for part in re.findall(r"[^.!?\n]{30,300}[.!?]", text))
        REAL.sort()
    limits = dict(limit.split("=", 1) for limit in chosen.limit)
    if chosen.no_keys:
        limits |= {f"{name}_API_KEY": "" for name in ("OPENAI", "XAI", "FRED")}
    databases = {name: f"ib_compare_{name.lower()}_{os.getpid()}" for name in ("Python", "Rust")}
    servers = {name: Server(seed=chosen.seed) for name in databases}
    for name, database in databases.items():
        subprocess.run(["createdb", "-T", "template0", database], check=True)
        Thread(target=servers[name].serve_forever, daemon=True).start()
    programs: list[Program] = []
    problems = 0

    def compare(title: str, python: object, rust: object) -> None:
        nonlocal problems
        if found := differences(python, rust):
            problems += len(found)
            print(f"DIFFERENT {title}")
            print("\n".join(f"    {line[:700]}" for line in found[:6]))

    try:
        worker = [sys.executable, __file__, "--worker", *(["--parallel"] if chosen.parallel else [])]
        migrate = [sys.executable, "-m", "alembic", "-c", "alembic.ini", "upgrade", "head"]
        engine = [str(ROOT / "native/target/debug/intellibot-call"), *([] if chosen.parallel else ["--one-at-a-time"])]
        for name in databases:
            env = environment(servers[name], databases[name], limits)
            in_python = name == "Python" or chosen.check_tool
            if in_python:
                subprocess.run(migrate, cwd=ROOT / "backend", env={**os.environ, **env}, check=True, capture_output=True)
            log = Path(tempfile.gettempdir()) / f"{databases[name]}.log"
            programs.append(Program(name, worker if in_python else engine, env, log))
        for case in [*cases, {"rerun": 1}, {"rerun": 4}]:
            method = "analyses.rerun" if "rerun" in case else "analyses.create"
            params = {"id": case["rerun"]} if "rerun" in case else case
            with ThreadPoolExecutor() as both:
                numbers = list(both.map(lambda program: analyze(program, method, params), programs))
            for part in ("get", "progress", "ledger"):
                left, right = (
                    scrub(program.ask(f"analyses.{part}", {"id": number}))
                    for program, number in zip(programs, numbers, strict=True)
                )
                if part == "ledger":
                    left, right = ledger_in_order(left), ledger_in_order(right)
                compare(f"analyses.{part} for {case}", left, right)
        total = 0
        for table in TABLES:
            left, right = rows(databases["Python"], table), rows(databases["Rust"], table)
            total += len(left)
            if table in UNORDERED:
                left, right = only_in(left, right), only_in(right, left)
            if len(left) != len(right):
                problems += 1
                print(f"DIFFERENT number of rows in {table}: Python {len(left)}, Rust {len(right)}")
            for one, other in zip(left, right):
                compare(f"row in {table}", one, other)
        python_log, rust_log = (server.log for server in servers.values())
        missing, extra = only_in(python_log, rust_log), only_in(rust_log, python_log)
        problems += len(missing) + len(extra)
        for number in range(min(3, max(len(missing), len(extra)))):
            print("REQUEST", *(first_difference(missing[number:], extra[number:])), sep="\n    ")
        print(f"Seed {chosen.seed}: {len(cases) + 2} analyses, {total} rows and {len(python_log)} requests compared.")
        print(f"DIFFERENT: {problems}" if problems else "IDENTICAL")
        return bool(problems)
    finally:
        for program in programs:
            program.process.kill()
            program.process.wait()
        if not chosen.keep:
            for database in databases.values():
                subprocess.run(["dropdb", "--force", database], check=False)


if __name__ == "__main__":
    sys.exit(main())
