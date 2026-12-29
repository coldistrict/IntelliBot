# IntelliBot

IntelliBot is the project behind **Polymarket Copilot**, a local research desk for Yes/No questions. Pick a market or write a claim. See which sources moved the forecast and, once the market resolves, whether the forecast was more accurate than the original price.

> Will the Aurora Line open by June 30?

![Polymarket Copilot research desk showing the Aurora Line at 54% Yes and its price over the past week](docs/images/desk.png)

*The running app calculated the forecasts and scores shown here using fictional markets, sources, model replies, journal entries and outcomes. A fresh install starts with an empty history.*

## Why 61.8% Yes can still mean “No edge”

The first passenger train is scheduled for June 18. Inspectors found a signal fault and require another safety test. Only passenger service counts under the market rules.

The **Polymarket prior** is 54%, halfway between the 53¢ bid and 55¢ ask. The timetable carries more weight than the report of the fault. That moves the **Model YES read** to 61.8%. A separate, experimental **blind read** gives 67% without receiving the quote. It never changes the headline forecast.

![Analysis showing the 61.8% forecast, the 7.8-point difference, the 54% prior, the blind read and No edge](docs/images/forecast.png)

The **7.8 points** measure disagreement with the midpoint. For a lean, IntelliBot compares a conservative estimate with the asking price plus a two-point buffer. Here the lower estimate is 48.2%, below the 57% threshold. Open **How this was calculated** to inspect the source passages, weights and uncertainty.

[How research works](docs/manual-analysis-strategy.md) · [Source quality](docs/SOURCE_POLICY.md) · [Blind read](docs/BLIND_READ.md) · [Price comparisons](docs/EDGE_THESIS.md)

## Check the outcome

In this example the line opened on time. A Yes outcome gives the forecast a Brier score of **0.1461** and the original market price **0.2116**. Lower is better. Across all four resolved examples, the market scores slightly better.

![Scoreboard comparing four resolved forecasts with the market, blind estimates and journal entries, with one market pending](docs/images/scoreboard.png)

Use the **Decision journal** to record your own view. The [scoreboard](docs/manual-analysis-strategy.md#scoring-resolved-markets) includes eligible reruns, so several forecasts can describe one market. All returns are simulated at $100 per qualifying lean. IntelliBot cannot connect a wallet or place orders.

## Run locally

Use a POSIX shell with Git, Node.js 22, pnpm 10.33.0, uv, Python 3.12, `make` and a running Docker engine with Compose.

```sh
git clone https://github.com/coldistrict/IntelliBot.git
cd IntelliBot
test -f .env || cp .env.example .env
pnpm install --frozen-lockfile
uv sync --project backend --locked
docker compose up -d --wait postgres
pnpm --filter backend db:upgrade
make start
```

`make start` builds the pages when they have changed, then runs the whole app from one Python process. Open `http://localhost:3000`. **No keys are needed** to browse public markets, inspect price history or save bookmarks. Try **New analysis** with a custom claim. Reports without usable external sources are marked invalid and excluded from scoring.

On a Mac, `make mac-app` builds [`mac/build/IntelliBot.app`](docs/PREREQUISITES.md#mac-app), a window that starts and stops the app by itself. A [native version in Rust and Swift](docs/NATIVE_APP.md), which needs no Python or Node to run, is built with `make native-app`.

For web research and model analysis, configure Tavily and OpenAI in the root `.env`. xAI and FRED are optional. Market search, research and resolution checks use the network. Questions and evidence can reach external providers. Analysis and reruns can incur charges.

Keep the unauthenticated app on loopback. PostgreSQL stores research locally. Press Ctrl+C and run `docker compose stop postgres` to stop without deleting it.

[Setup, privacy and costs](docs/PREREQUISITES.md) · [FastAPI backend](backend/README.md) · [Next.js pages](frontend/app)

## Verify without provider keys

After installing dependencies, stop the app and run these checks from the repository root.

```sh
pnpm --filter backend typecheck
pnpm --filter backend test
pnpm --filter frontend lint
pnpm --filter frontend typecheck
pnpm --filter frontend test
pnpm --filter frontend build
```

[What the checks cover and how to try the app](docs/PREREQUISITES.md#verification)
