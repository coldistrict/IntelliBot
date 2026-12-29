# Native Mac app

`native/` holds IntelliBot as one Mac app: a core in Rust and screens in Swift. It uses no Python, Node, browser or local web server while it runs. The Python app in `backend/` and `frontend/` is still the reference and stays until the native app has replaced it.

## Build and run

You need an Apple silicon Mac with macOS 15 or newer, Apple's command line tools (`xcode-select --install`), Rust (`brew install rustup && rustup default stable`) and a running [PostgreSQL 16 server](PREREQUISITES.md#postgresql-without-docker).

```sh
make native-app
```

This builds `native/build/IntelliBot.app`. `./native/build.sh --debug` builds faster while changing code.

### First use with your own research

1. Quit the Python app. Only one of the two should use the database at a time.
2. Put `DATABASE_URL` in `~/Library/Application Support/IntelliBot/settings.env`. Keep API keys out of this file.
3. Run `make native-install`, which builds the app and puts it in `~/Applications`. Open it. In its Settings, enter the API keys or choose **Copy Keys From the Old App**.
   `~/Applications/IntelliBot.app/Contents/MacOS/IntelliBot --copy-keys` does the same. It never shows a key or replaces a saved one.

### Updates

Quit the app, run `make native-install` and open it again. macOS then asks for the Mac password once per saved
key: choose **Always Allow**. The build is signed on this Mac without a developer certificate, so macOS treats each
one as a new program.

### Backups

While the app is open it copies the database once a day to
`~/Library/Application Support/IntelliBot/backups/daily` and keeps the last 14 copies. **Settings > Backup** shows
the last one and can add a second place, such as iCloud Drive or another disk. A copy holds no API keys and no
saved markets, which are bookmarks in the app's preferences.

To restore a copy, quit the app and put it in a new database, so that nothing is overwritten:

```sh
PG=/opt/homebrew/opt/postgresql@16/bin
$PG/createdb -p 5433 polymarket_restored
$PG/pg_restore -p 5433 --exit-on-error -d polymarket_restored "path/to/the copy.dump"
```

Then change the database name at the end of `DATABASE_URL` in `settings.env`. Keep the table owners (no
`--no-owner`). Otherwise the app cannot read the tables and reports an unknown database version.

## How it fits together

```
Swift screens  ──  two C functions, JSON  ──  Rust core  ──  PostgreSQL
                                                  └───────  OpenAI, xAI, Tavily, FRED, Polymarket
```

| Part | Holds |
| --- | --- |
| `native/app` | The windows, menus, Keychain and bookmarks. |
| `crates/engine` | The functions Swift calls, reports, the journal and the worker that runs analyses. |
| `crates/pipeline` | One analysis, from the question to the published forecast. |
| `crates/providers` | Every outside service, plus markets, the scoreboard, outcome checks and billing. |
| `crates/core` | What the others share: tables, settings, the ledger and its limits, scoring, cache keys. |

- **Boundary.** The core is a static library linked into the app. Swift sends a method and JSON, such as `analyses.get` and `{"id": 47}`. An answer has the same JSON shape as the Python API, so the two can be compared directly.
- **Database.** The same PostgreSQL schema. The core creates the tables in an empty database and refuses a version it does not know. It never migrates one.
- **Threads.** The core uses plain threads, like the Python worker. Up to six model calls run at once, and no database transaction stays open while one waits.
- **One owner.** A lock in the database stops a second native app from using it. While a program that sets no connection name, such as the Python app, is connected, unfinished analyses are left alone. Otherwise both could pay for the same run.
- **Settings.** Keychain keys come first, then the environment, then `~/Library/Application Support/IntelliBot/settings.env` or, without that file, the project's `.env`.
- **SwiftUI without Xcode.** The macOS 27 SDK needs a compiler plugin that only Xcode has, so the build uses the macOS 26.5 SDK from the command line tools.

### Choices and reasons

| Choice | Reason |
| --- | --- |
| Rust linked into the app, not a second process | Nothing to start, watch or stop, and no open port. |
| Keep PostgreSQL | Saved research opens unchanged, and the Python app can still read it. |
| Copy Python's prompts, rounding and cache keys exactly | Saved model replies stay valid and scores stay comparable. |
| Its own web page reader in place of Trafilatura | Trafilatura needs Python. The extracted text can differ slightly on complex pages. |
| Bookmarks in the app's own preferences | They were private to each browser before, so there is nothing to share. |
| The journal is a plain column, not a system inspector | Next to the sidebar in a narrow window, the system inspector made the app crash. |
| After a database outage the app takes its lock back and continues stopped analyses | Otherwise a second copy could open and pay for the same analyses again. |
| The name of a backup says its database, time and number of analyses | There is no second record that could disagree with the files. A copy with more analyses than the newest is never removed. |
| The scoreboard counts each market once and gives no verdict below 30 markets | Repeated runs on one market are not new evidence, and a few results are mostly luck. |
| "Worth researching" shows its rule and gives no score | A score would look like a forecast. The rule is a fixed filter that anyone can check. |
| Without `DATABASE_URL` the app stops with a message | The Python app's default is port 5432, which can be the wrong database. |
| Its own app identity and log file | The old and new app can be installed side by side. |

## Proof that it matches Python

| Check | Command |
| --- | --- |
| Rust tests, ported from `backend/tests` | `cd native && cargo test --workspace` |
| Swift logic tests | `native/test-app.sh` |
| Both, with formatting and lint | `make native-test` |
| Every read answer, against the saved Python answers | `cargo test -p ib-engine saved_answers` |
| Every read answer except the scoreboard, on one database | `native/tools/compare_reads.py` with `DATABASE_URL` set to a copy |
| Whole analyses on the same canned replies, including every request sent | `native/tools/compare_runs.py`, see below |

The comparison tools run with the backend's Python (`uv run --project backend python …`). They need no keys and cost nothing.

`compare_runs.py` makes both programs run the same questions and compares every stored row, every
screen's answer and every request sent. Useful options:

- `--rounds N` tries N different sets of canned replies, failures included.
- `--limit MAX_RUN_CALLS=15` (or tokens, cost, time) stops analyses at a limit.
- `--no-keys` leaves only the fixed rules to decide.
- `--texts DATABASE` uses questions and source texts saved in that database.
- `--parallel` sends six evidence calls at once, as the apps do. Timing then decides which call meets
  a limit, so even Python differs from itself.

Two differences are expected and hidden by the tool: Rust writes some times in UTC instead of local
time, and Python uses up a document number for a page that it then throws away.

Other known differences, which these runs do not show:

- The page reader keeps similar but not identical text on real web pages. On ten pages it was not
  tuned on, it scored 0.80 of 1 for word overlap with Trafilatura.
- The app ignores the Mac's own proxy settings and uses one proxy for http and https.
- Error messages from FRED never contain the address, which holds the key.
- Pages over 10 MB or slower than 20 seconds are given up.

Both comparison tools import `backend/`, so they end with the Python app. What stays is
`crates/engine/saved`: a small database of invented analyses and the 87 answers that the Python app
gave from it on December 29, 2026. A Rust test compares every report, ledger, progress, list and
scoreboard answer with them. It differs from Python only in the wording of four "not valid" messages.
When an answer changes on purpose, `SAVE_ANSWERS=1 cargo test -p ib-engine saved_answers` stores the
new ones, and the commit says why.

## Feature checklist

Tick a line only after it worked in the native window.

**Overview**
- [x] Trending markets, one per event, with the price chart and 1 day, 1 week, 1 month and all-time ranges
- [x] Market search, saved markets, recent analyses

**Markets**
- [x] Browse, search, sort and filter live markets, load more, save
- [x] High-chance return card and research edge signal
- [x] Market detail: prices, chart, rules, past analyses, Analyze

- [x] Worth researching: open questions that end in 3 to 30 days, one per event, by topic

**New analysis**
- [x] Claim, address or market, template, options, match preview and explicit choice

**Report**
- [x] Progress while it runs, partial results, failure and rerun
- [x] Forecast, brief, evidence, sources, social signal, blind read, how it was calculated
- [x] Execution ledger, decision journal (before and after), review

**History and scoreboard**
- [x] Search, status and template filters, pages
- [x] Scoreboard with every section, and Check for resolutions
- [x] Each market counts once, and "Too early to tell" below 30 markets

**App**
- [x] Settings: provider status, Check keys, billing
- [x] Keys copied from the Python app, and accepted by OpenAI, Grok and Tavily
- [x] One analysis with real providers, on December 29, 2026: 112 model calls, none failed, 2m 19s, $0.51 in model cost. It was saved with a published forecast and blind read v2, and no earlier row changed
- [ ] Typing and saving a key in Settings, then Quit and Reopen. The Keychain code passed a direct test with made-up values
- [x] Quit warning during an analysis
- [x] Clear message and retry when the database is not running
- [ ] Outside links, Open on Polymarket included, open in the default browser. Written, not clicked yet
- [x] Log file and Show Log
- [x] Daily backup, its status in Settings, a second folder, and a warning on the Overview
- [x] Interrupted analyses continue, scheduled outcome checks run
- [x] Limits on calls, tokens, cost and time. The call limit was seen in the window, the others only in the comparison runs

Everything ticked was used in the app's own window. Apart from the keys and the one real analysis, that was with a disposable database and with canned providers or Polymarket's public feed. A backup of the real database, restored into a separate one, had the same 8,213 rows in 19 tables.

### Not checked in the window

- VoiceOver, right-click menus, reading values off the chart with the pointer, and the list of trusted posts.
- The notice shown when a market comes from a saved snapshot.
