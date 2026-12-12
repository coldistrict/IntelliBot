# Polymarket Copilot

A local research workspace for Yes/No markets and custom claims. Compare a forecast with the price available at the time, inspect its evidence, and track how forecasts turn out. All positions and returns are simulated. The app has no order placement or wallet connection.

## Run locally

Use Node.js 22, pnpm 10.33, uv with Python 3.12, and Docker Compose. See [prerequisites and optional providers](docs/PREREQUISITES.md).

Run these commands from the repository root. The first line keeps an existing `.env` intact.

```sh
test -f .env || cp .env.example .env
pnpm install --frozen-lockfile
uv sync --project backend
docker compose up -d --wait postgres
pnpm --filter backend db:upgrade
pnpm dev
```

Open [the research desk](http://localhost:3000). The [FastAPI docs](http://localhost:8000/docs) describe the local API. Keep the app on loopback. The API has no sign-in and can start billable work with configured credentials.

PostgreSQL stores reports, journals and outcomes in the Compose volume `postgres-data`. Stop the servers with Ctrl+C and the database with `docker compose stop postgres`. Keep the volume to retain your research.

## Using the app

- **Overview** shows a live selection of markets and recent analyses. Press `/` to search. Select a trending market to change the chart. Use the arrow keys, Home or End to inspect historical prices.
- **Markets** supports search, sorting, price filters and saved markets. Bookmarks stay in this browser. Opening a bookmark loads fresh prices. The public feeds use Polymarket Gamma and the [Data API for price history](https://docs.polymarket.com/api-reference/markets/get-a-tokens-price-history).
- **New analysis** accepts a claim, a market URL or a numeric market ID. Preview possible matches or turn linking off to keep a claim separate. For events with multiple outcomes, select an individual market. Running or rerunning research can send the question to configured providers and incur charges.
- **History** searches saved analyses and filters by status and template. Each attempt has its own evidence, calculation details and journal. Runs without usable external sources are marked invalid and excluded from scoring.
- **Scoreboard** compares eligible published forecasts with resolved outcomes, including the market baseline and a simulated $100 per lean. Resolutions are checked on startup and hourly by default. Use **Check for resolutions** for a manual refresh. Set `OUTCOME_REFRESH_ENABLED=false` to disable automatic checks.
- **Settings** checks model access and Tavily usage metadata on demand. The check makes no model generation or paid search request. A successful response does not establish available funds, remaining quota or successful inference.

## Configuration and cost estimates

Keep secrets in the gitignored root `.env`. Restart the backend after provider changes. Restart the frontend after changing the public API URL, and rebuild it when using a production build. Use the same host and port in `FRONTEND_URL` as in the browser.

The estimate uses recorded model usage. For OpenAI the default rates follow [GPT-5.4 mini standard pricing](https://developers.openai.com/api/docs/models/gpt-5.4-mini). If you switch models, set the three OpenAI per-million rates in your local `.env` using the names from `.env.example`. For xAI the app prefers [the cost returned by the provider](https://docs.grok.com/developers/cost-tracking) and falls back to [Grok 4.3 token rates](https://docs.grok.com/developers/pricing). Local cache hits add no model charges. Separate search costs and calls without usage data can be missing. The per-run budget checks recorded usage before the next model call, so a final call can exceed it.

The former `POST /api/analyses/auto-scan/run` endpoint is retired and returns HTTP 410. Its placeholder did not scan markets. To automate real research, select a market from `GET /api/markets/discover` and submit its ID to `POST /api/analyses/manual`.

## Development checks

```sh
pnpm --filter backend typecheck
pnpm --filter backend test
pnpm --filter frontend lint
pnpm --filter frontend typecheck
pnpm --filter frontend test
pnpm --filter frontend build
```

After changing API schemas, run `pnpm --filter frontend generate:api-types` and include the generated types in the change. The frontend tests compare the checked-in types with FastAPI's exported schema.

For a local production preview, stop the dev servers and build the frontend. Run the [backend](backend/README.md) in one terminal and `pnpm --filter frontend start` in another.
