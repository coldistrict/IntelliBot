# Prerequisites

Install Node.js 22, pnpm 10.33, uv with Python 3.12, and Docker Desktop or another Docker engine with Compose. The [local setup](../README.md#run-locally) uses ports 3000, 8000 and 5432. If you change the PostgreSQL port or credentials, update `DATABASE_URL` to match the running database.

## Provider access

Public market discovery, price charts, bookmarks, saved reports and the scoreboard work without provider keys. A custom claim can run with limited functionality. Missing providers can leave a run without enough evidence to publish a forecast.

| Root .env setting | Purpose |
| --- | --- |
| `OPENAI_API_KEY` | Structured analysis and synthesis |
| `TAVILY_API_KEY` | Web search for supporting evidence |
| `XAI_API_KEY` | Optional live X intelligence with Grok |
| `FRED_API_KEY` | Optional economic time series |
| `PREMIUM_SESSION_STATE_PATH` | Local browser state for sources you already have permission to access |
| `OPENAI_ADMIN_API_KEY` | Optional organization cost reporting |
| `OPENAI_MONTHLY_BUDGET_USD` | Optional monthly amount for estimating remaining OpenAI budget |
| `XAI_MANAGEMENT_API_KEY` and `XAI_TEAM_ID` | Optional prepaid balance reporting |

Use **Settings → Check keys** after restarting the backend. Billing credentials are independent of research keys. Keep browser state, API keys and billing credentials out of version control. No trading credentials are needed.
