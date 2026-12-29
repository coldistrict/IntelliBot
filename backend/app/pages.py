"""Serve the built frontend, so the whole app runs from one Python process."""

import re
import stat
from pathlib import Path
from urllib.parse import urlencode

from fastapi import FastAPI
from fastapi.responses import PlainTextResponse, RedirectResponse, Response
from starlette.datastructures import QueryParams
from starlette.exceptions import HTTPException
from starlette.staticfiles import StaticFiles
from starlette.types import Scope

from app.config.settings import ROOT_DIR

PAGES_DIR = ROOT_DIR / "frontend" / "out"
# Bookmarks from before the pages were files, such as /analyses/47. The new page is "view".
OLD_ADDRESS = re.compile(r"(analyses|markets)/(?!view(?:\.|$))([^/]+)")


class StaticPages(StaticFiles):
    def lookup_path(self, path: str):
        found = super().lookup_path(path)
        if found[1] is None or stat.S_ISDIR(found[1].st_mode):
            # The page at /history is the file history.html. /markets is a folder as well.
            page = super().lookup_path(f"{path}.html")
            if page[1] is not None:
                return page
        return found

    async def get_response(self, path: str, scope: Scope) -> Response:
        if path == "api" or path.startswith("api/"):
            # An unknown API address must stay a JSON error, never a web page.
            raise HTTPException(status_code=404)
        old = OLD_ADDRESS.fullmatch(path)
        if old:
            query = [("id", old[2]), *QueryParams(scope["query_string"]).multi_items()]
            return RedirectResponse(f"/{old[1]}/view?{urlencode(query)}")
        response = await super().get_response(path, scope)
        # Files under _next/static have a content hash in their name. Anything else must be
        # checked again, or the browser would keep showing pages from an older build.
        response.headers["Cache-Control"] = (
            "public, max-age=31536000, immutable"
            if path.startswith("_next/static/") and response.status_code < 400
            else "no-cache"
        )
        return response


def add_pages(app: FastAPI, directory: Path = PAGES_DIR) -> None:
    """Call this after the API routes are added, because the pages answer every other address."""
    if (directory / "index.html").is_file():
        app.mount("/", StaticPages(directory=directory, html=True), name="pages")
        return

    @app.get("/", include_in_schema=False)
    def pages_missing() -> PlainTextResponse:
        return PlainTextResponse(
            "The pages are not built yet. Run `make start` in the project folder.", status_code=503
        )
