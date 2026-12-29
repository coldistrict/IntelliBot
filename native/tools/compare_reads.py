"""Check that Rust and the Python app give the same answers from the same database.

usage: DATABASE_URL=... python native/tools/compare_reads.py [path to intellibot-call]

Runs the Python routes in this process and the Rust engine as a second process. Neither
starts its background jobs, and both only read.
"""

import json
import os
import subprocess
import sys
from datetime import UTC, datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "backend"))

START = datetime.now(UTC)


def ids(table: str) -> list[int]:
    from app.db.session import get_session_factory
    from sqlalchemy import text

    with get_session_factory()() as session:
        return [row[0] for row in session.execute(text(f"SELECT id FROM {table} ORDER BY id"))]


def requests() -> list[tuple[str, str, dict]]:
    """Python address, Rust method and its parameters."""
    pairs = [
        ("/api/calibration/scoreboard", "calibration.scoreboard", {}),
        ("/api/providers/status", "providers.status", {}),
        ("/api/providers/billing", "providers.billing", {}),
    ]
    for query in (
        {}, {"limit": 100}, {"limit": 5, "offset": 3}, {"q": "fed"}, {"q": "SPAIN"}, {"q": "100%"},
        {"q": "_"}, {"state": "active"}, {"state": "complete"}, {"state": "failed"},
        {"template": "macro_policy"}, {"template": "legal_case", "q": "court"}, {"limit": 0},
        {"state": "nonsense"}, {"template": "nonsense"}, {"polymarket_id": "nothing"},
    ):
        pairs.append(("/api/analyses", "analyses.list", query))
    for query in ({"limit": 100}, {"limit": 7, "offset": 2}, {"limit": 101}):
        pairs.append(("/api/markets", "markets.list", query))
    for analysis in [*ids("analysis_requests"), 999_999]:
        pairs.append((f"/api/analyses/{analysis}", "analyses.get", {"id": analysis}))
        for part in ("progress", "ledger", "journal"):
            pairs.append((f"/api/analyses/{analysis}/{part}", f"analyses.{part}", {"id": analysis}))
    for market in [*ids("markets"), 999_999]:
        pairs.append((f"/api/markets/{market}", "markets.get", {"id": market}))
    return pairs


def scrub(value: object, key: str = "") -> object:
    """Hide what depends on the clock: times made during this run, and days until a deadline."""
    if isinstance(value, dict):
        return {name: scrub(item, name) for name, item in value.items()}
    if isinstance(value, list):
        return [scrub(item) for item in value]
    if key in ("last_updated_at", "refreshed_at") and isinstance(value, str):
        return "now" if datetime.fromisoformat(value) >= START else value
    return value


def differences(left: object, right: object, path: str = "") -> list[str]:
    if isinstance(left, dict) and isinstance(right, dict):
        found = []
        for name in sorted(left.keys() | right.keys()):
            if name not in left or name not in right:
                found.append(f"{path}.{name} only in {'Python' if name in left else 'Rust'}")
            else:
                found += differences(left[name], right[name], f"{path}.{name}")
        return found
    if isinstance(left, list) and isinstance(right, list) and len(left) == len(right):
        return [d for i, pair in enumerate(zip(left, right)) for d in differences(*pair, f"{path}[{i}]")]
    if left == right and type(left) is type(right):
        return []
    if path.endswith("days_remaining") and isinstance(left, float) and isinstance(right, float) and abs(left - right) < 0.01:
        return []  # The programs answer a few seconds apart.
    return [f"{path}: Python {str(left)[:200]!r}, Rust {str(right)[:200]!r}"]


def main() -> int:
    # Without an address both programs would use the default one, which can be real research.
    if "DATABASE_URL" not in os.environ:
        raise SystemExit("Set DATABASE_URL to a disposable copy first.")
    for name in ("OPENAI", "XAI", "TAVILY", "FRED", "OPENAI_ADMIN", "XAI_MANAGEMENT"):
        os.environ[f"{name}_API_KEY"] = ""
    from app.main import app
    from fastapi.testclient import TestClient

    binary = sys.argv[1] if len(sys.argv) > 1 else str(ROOT / "native/target/debug/intellibot-call")
    pairs = requests()
    lines = "".join(f"{method} {json.dumps(params)}\n" for _, method, params in pairs)
    run = subprocess.run([binary], input=lines, capture_output=True, text=True, check=True)
    answers = [json.loads(line) for line in run.stdout.splitlines()]
    client = TestClient(app, raise_server_exceptions=False)
    wrong: dict[str, int] = {}
    size = 0
    for (address, method, params), rust in zip(pairs, answers, strict=True):
        query = {} if address.rsplit("/", 1)[-1].isdigit() or "id" in params else params
        reply = client.get(address, params=query)
        size += len(reply.content)
        if reply.is_success:
            python = {"ok": reply.json()}
        else:
            detail = reply.json().get("detail")
            python = {"error": {"status": reply.status_code, "detail": detail}}
            if reply.status_code == 422 and "error" in rust:
                python["error"]["detail"] = rust["error"]["detail"]  # The wording differs on purpose.
        found = differences(scrub(python), scrub(rust))
        if found:
            wrong[method] = wrong.get(method, 0) + 1
            if wrong[method] <= 3:
                print(f"DIFFERENT {method} {params}")
                print("\n".join(f"    {line}" for line in found[:8]))
    print(f"{len(pairs)} answers compared, {size:,} characters from Python.")
    print(f"DIFFERENT: {wrong}" if wrong else "IDENTICAL")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
