import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from app.pages import add_pages


@pytest.fixture
def pages(tmp_path):
    out = tmp_path / "out"
    for name, text in {
        "index.html": "overview",
        "history.html": "history",
        "history.txt": "history data",
        "markets.html": "market list",
        "markets/view.html": "one market",
        "analyses/view.html": "one analysis",
        "404.html": "page not found",
        "_next/static/app-1a2b.js": "script",
    }.items():
        path = out / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    (tmp_path / "secret.txt").write_text("private")
    app = FastAPI()

    @app.get("/api/known")
    def known():
        return {"ok": True}

    add_pages(app, out)
    return TestClient(app, follow_redirects=False)


@pytest.mark.parametrize(
    ("address", "text"),
    [
        ("/", "overview"),
        ("/history", "history"),
        ("/history.txt?_rsc=abc", "history data"),
        ("/markets?q=fed&view=popular", "market list"),
        ("/markets/view?id=123", "one market"),
        ("/analyses/view?id=47", "one analysis"),
    ],
)
def test_each_address_returns_its_page(pages, address, text):
    response = pages.get(address)
    assert (response.status_code, response.text) == (200, text)
    assert response.headers["cache-control"] == "no-cache"


@pytest.mark.parametrize(
    ("old", "new"),
    [
        ("/analyses/47", "/analyses/view?id=47"),
        ("/markets/516710?stake=50&chance=70", "/markets/view?id=516710&stake=50&chance=70"),
        ("/markets/a%26id%3D2", "/markets/view?id=a%26id%3D2"),
    ],
)
def test_old_bookmarks_open_the_new_page(pages, old, new):
    response = pages.get(old)
    assert (response.status_code, response.headers["location"]) == (307, new)


def test_unknown_addresses(pages):
    assert pages.get("/api/known").json() == {"ok": True}
    for call in (pages.get, pages.post):
        response = call("/api/unknown")
        assert (response.status_code, response.json()) == (404, {"detail": "Not Found"})
    missing = pages.get("/nothing-here")
    assert (missing.status_code, missing.text) == (404, "page not found")
    assert pages.get("/" + "x" * 5000).status_code == 404
    assert pages.get("/markets/" + "x" * 5000).status_code == 307
    for escape in ("/../secret.txt", "/%2e%2e/secret.txt", "/markets/%2e%2e/%2e%2e/secret.txt"):
        assert "private" not in pages.get(escape).text


def test_only_hashed_files_are_kept_by_the_browser(pages):
    script = pages.get("/_next/static/app-1a2b.js")
    assert "immutable" in script.headers["cache-control"]
    assert pages.get("/_next/static/gone.js").headers["cache-control"] == "no-cache"


def test_missing_build_says_what_to_do(tmp_path):
    app = FastAPI()
    add_pages(app, tmp_path)
    response = TestClient(app).get("/")
    assert response.status_code == 503
    assert "make start" in response.text
