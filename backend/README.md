# Polymarket Copilot API

From the repository root, follow the [local setup](../README.md#run-locally) through the migration step. `make start` builds the pages and serves them together with the API. To run only this process, with the pages from the last build if there is one, use the following command.

```sh
uv run --project backend uvicorn app.main:app --app-dir backend --host 127.0.0.1 --port 8000
```

Use `pnpm --filter backend dev` for automatic reloads. Keep one worker because the dispatcher and resolution scheduler run inside this process.

Tests use isolated database fixtures. Run `pnpm --filter backend test` to execute them, and `pnpm --filter backend typecheck` for Ruff and mypy. After API schema changes, regenerate the frontend types with `pnpm --filter frontend generate:api-types`.
