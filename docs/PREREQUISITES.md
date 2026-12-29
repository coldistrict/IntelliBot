# Running IntelliBot locally

## First start

Use a POSIX shell with Git, Node.js 22, pnpm 10.33.0, uv, Python 3.12, `make` and Docker Compose v2 or newer with `--wait` support. Start Docker Desktop or your Docker engine. The [backend pins Python 3.12](../backend/.python-version). If needed, install that version with `uv python install 3.12`. The first install needs network access for dependencies and the PostgreSQL 16 image.

Follow [Run locally](../README.md#run-locally) in a new checkout. The example configuration is enough for browsing. Check that ports 3000 and 5432 are free. Always run the commands from the repository root.

| Address | Expected response |
| --- | --- |
| `http://localhost:3000` | The Polymarket Copilot research desk |
| `http://localhost:3000/api/health` | JSON with `"status":"ok"` |
| `http://localhost:3000/docs` | FastAPI's interactive API reference |

The health route checks the server process. Open **History** to check database access. If the desk reports a feed outage, check the public network connection separately. A new installation has no saved forecasts or demo data.

Stop the app with Ctrl+C. Stop PostgreSQL with `docker compose stop postgres`. To return, run `docker compose up -d --wait postgres`, then `make start`. You can also [run PostgreSQL without Docker](#postgresql-without-docker). After pulling updates, repeat the dependency and migration commands before starting the app.

To change the code, run `pnpm dev` instead. It reloads the pages on port 3000 and the API on port 8000. Stop `make start` first, because each one runs its own analysis worker.

## PostgreSQL without Docker

The app needs a PostgreSQL 16 server and does not care who runs it. On a Mac, Homebrew's uses far less memory than Docker Desktop.

1. Run `brew install postgresql@16`.
2. In `/opt/homebrew/var/postgresql@16/postgresql.conf`, set `port = 5433`, `timezone = 'UTC'` and `wal_sync_method = fsync_writethrough`. The other port keeps Docker's database usable. The last setting makes macOS write each save to the disk itself. Homebrew lets local programs connect without a password. To require one, replace `trust` with `scram-sha-256` on the `host` lines of `pg_hba.conf` in the same folder.
3. Run `brew services start postgresql@16`. It also starts at login.
4. Create the user and database named in `.env`, and change the port in `DATABASE_URL` to 5433. Leave `POSTGRES_PORT` alone, because only Compose reads it.
5. Run `pnpm --filter backend db:upgrade` for a new database, or restore a `pg_dump` of the old one.

`docker compose` and `make db-up` still control only the Docker database. To go back to it, start it and change the port in `DATABASE_URL` back to 5432. Research saved in one database does not appear in the other.

## Mac app

`make mac-app` builds `mac/build/IntelliBot.app` with Apple's command line tools (`xcode-select --install`). Drag it to Applications if you like. It runs the code and pages in this folder, so keep the folder and build again after pulling updates or moving it. PostgreSQL must be running. If it is not, the app says so and offers to try again.

- Opening the app starts the Python process on port 3000. Quitting stops it, and warns first if an analysis is running. If `make start` is already running, the window uses that and leaves it running.
- **IntelliBot > API Keys** saves provider keys in the macOS Keychain. A saved key is used instead of the one in `.env`. After a new build, macOS asks once per key whether the app may read it.
- Bookmarks saved in a browser do not appear in the app, because each keeps its own local storage.
- The log of the latest run is `~/Library/Logs/IntelliBot.log`.

The [native Mac app](NATIVE_APP.md) is a separate program in Rust and Swift. It uses the same database, but run only one of the two at a time.

## Configuration and data

- Copy [`.env.example`](../.env.example) only if the root `.env` is absent. Check for conflicting exported environment variables. Restart the backend after provider changes. `FRONTEND_URL` and `NEXT_PUBLIC_API_BASE_URL` only matter for `pnpm dev`, where the pages and the API use different ports. Match `FRONTEND_URL` to the browser origin, including the hostname. Only put public values in `NEXT_PUBLIC_*`.
- The app and database bind to loopback. Keep them there. Anyone who can reach this unauthenticated API can read research or start billable runs. Use one backend worker. It dispatches analyses and runs scheduled checks in the same process.
- The Compose project owns the `postgres-data` volume. It holds claims, source text, reports, journal entries, model cache, execution records and outcomes. Stopping containers keeps this data. Deleting the volume loses it. Bookmarks are in browser local storage and can include a market title and image URL. The browser keeps them per address, so `localhost:3000` and `127.0.0.1:3000` have separate lists.
- For a separate database in another checkout, set a unique `COMPOSE_PROJECT_NAME` **and** `POSTGRES_CONTAINER_NAME` in that checkout's root `.env` before starting Compose. If the database port is busy, change `POSTGRES_PORT` and the port in `DATABASE_URL` together. Confirm the target database before migrating. Stop the first app before reusing its port, or choose another with `make start PORT=3100`.
- Keep credentials, database backups, browser state, logs and reports private. The repository ignores the root `.env`. A clone does not include the database, provider keys or browser storage.

## Network and optional providers

**Markets** uses public Polymarket Gamma data. Its price charts use the Data API. Browsers may fetch market images directly. Searches and claim matching can send query text to Polymarket, including when you preview matches. Turn off **Link a matching market** to skip matching. This leaves other research providers enabled.

The backend may fetch source pages directly and send questions, rules, passages and derived facts to configured services. Keep sensitive information out of claims. External access, limits and supported models depend on the provider.

| Root `.env` variable | What it enables |
| --- | --- |
| `TAVILY_API_KEY` | Web and news search. The backend can use search excerpts when the article cannot be read. |
| `OPENAI_API_KEY` | Structured rule parsing, fact extraction and verification, evidence judgments, summaries and the optional blind estimate. |
| `XAI_API_KEY` | A second evidence judge and Grok search on X. Disabling **Include live X intelligence** skips social search. Grok can still assess articles. |
| `FRED_API_KEY` | Selected macroeconomic series for macro policy questions. |
| `OPENAI_ADMIN_API_KEY`, `OPENAI_MONTHLY_BUDGET_USD` | Optional organization cost reporting and an estimate against a user-entered monthly budget. |
| `XAI_MANAGEMENT_API_KEY`, `XAI_TEAM_ID` | Optional prepaid balance reporting. |

Billing credentials are unnecessary for research. **Settings** can request billing data if configured. **Check keys** requests model or usage metadata without generating a model response or running a search. A successful check does not guarantee inference access, funds or quota.

**Enable premium retrieval** allows paywalled results into the source set. The app only checks whether a file exists at `PREMIUM_SESSION_STATE_PATH`. It does not use the file to sign into publishers.

### Costs and background work

One analysis can make many calls, including separate judgments for individual facts. Rerunning starts another attempt. On startup the backend can requeue unfinished requests. With keys configured, this can incur charges. Public resolution checks run on startup and hourly by default. Set `OUTCOME_REFRESH_ENABLED=false` to disable scheduled checks. **Check for resolutions** remains available.

The [execution ledger](../backend/app/services/analysis_execution.py) estimates cost from recorded model usage. Local cache hits add no model charge. The OpenAI rates in `.env.example` are configurable per million tokens. Update all three when changing models. Both chat models must support reasoning, because requests set a reasoning effort and no temperature. xAI uses reported cost when available and fallback rates otherwise. Separate search charges and calls missing usage can be absent.

The default per-run checks are 200 model calls, 500,000 tokens, $5 estimated model spend and 600 seconds. Configure `MAX_RUN_CALLS`, `MAX_RUN_TOKENS`, `MAX_RUN_COST_USD` and `MAX_RUN_WALL_SECONDS` locally. Checks use recorded usage before another model call. Up to six evidence calls run at once, so the last few can exceed a limit. Use provider-side controls for spending limits.

## Verification

Run the [verification commands](../README.md#verify-without-provider-keys) after installing the locked dependencies. Use a clean environment and the blank provider entries from `.env.example`.

- Backend checks run Ruff, mypy and pytest. Temporary SQLite databases and controlled provider responses cover research, matching, journal isolation, failures, resolution and scoring. The [CI workflow](../.github/workflows/ci.yml) separately applies migrations to PostgreSQL. Its Mac job runs `make native-test` and builds the native app.
- Frontend checks run ESLint, TypeScript, Vitest and the static page build. The API contract test uses uv to export FastAPI's schema. After intentional schema edits, run `pnpm --filter frontend generate:api-types` and review the generated diff.

### Browser check without research keys

1. Open **Overview**. Choose a trending market, focus its chart and try Home and the arrow keys. Save the market, reload and check that it is still saved. This needs the public feeds.
2. With all keys blank, open **New analysis** and enter a fictional question. Turn off market linking, live X and premium retrieval. Select **Run analysis**. The report should explain that it lacks usable evidence and is excluded from scoring.
3. Record a percentage with **Save before view** and add a rationale with **Save after decision**. Reload to verify the entries. Rerun, then check that the new attempt has its own journal. Check **History** and **Scoreboard** for the request and excluded attempts.

The [README example](../README.md#intellibot) used the running frontend, API and a separate PostgreSQL database. Synthetic feeds and provider replies supplied five questions, four resolutions and one pending market. The [blind read tests](../backend/tests/test_blind_probability.py) and [scoreboard tests](../backend/tests/test_calibration.py) exercise these features without live inference. These checks do not measure predictive accuracy or provider availability.
