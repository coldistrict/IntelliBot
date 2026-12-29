# How the app is built

IntelliBot is one Mac app: a core in Rust and screens in Swift. It uses no browser, local web server or second process while it runs. The [setup guide](SETUP.md) lists the tools.

| Command | What it does |
| --- | --- |
| `make app` | Builds `native/build/IntelliBot.app`. `./native/build.sh --debug` is faster while changing code. |
| `make install` | Builds it and puts it in `~/Applications`. |
| `make demo` | Opens it with invented markets and model replies, in its own database. |
| `make test` | Checks format and lint, then runs the Rust and Swift tests. |

## How it fits together

```
Swift screens  ──  two C functions, JSON  ──  Rust core  ──  PostgreSQL
                                                  └───────  OpenAI, xAI, Tavily, FRED, Polymarket
```

| Part of `native/` | Holds |
| --- | --- |
| `app` | The windows, menus, Keychain and bookmarks. |
| `crates/engine` | The functions Swift calls, reports, the journal, backups and the worker that runs analyses. |
| `crates/pipeline` | One analysis, from the question to the published forecast. |
| `crates/providers` | Every outside service, plus markets, the scoreboard, outcome checks and billing. |
| `crates/core` | What the others share: tables, settings, the ledger and its limits, scoring, cache keys. |
| `demo` | A small server that answers in place of Polymarket, Tavily, OpenAI and xAI. |

- **Boundary.** The core is a static library linked into the app. Swift sends a method and JSON, such as `analyses.get` and `{"id": 47}`, and gets JSON back.
- **Database.** The core creates the tables in an empty database and refuses a version it does not know. It never migrates one.
- **Threads.** The core uses plain threads. Up to six model calls run at once, and no database transaction stays open while one waits.
- **One owner.** A lock in the database stops a second copy of the app from using it. While a program that sets no connection name is connected, unfinished analyses are left alone, because it could be running them.
- **Settings.** Keychain keys come first, then the environment, then `~/Library/Application Support/IntelliBot/settings.env`.
- **SwiftUI without Xcode.** The macOS 27 SDK needs a compiler plugin that only Xcode has, so the build uses the macOS 26.5 SDK from the command line tools.

## Choices and reasons

| Choice | Reason |
| --- | --- |
| Rust linked into the app, not a second process | Nothing to start, watch or stop, and no open port. |
| PostgreSQL | Research saved by the earlier Python app opens unchanged. |
| Prompts, rounding and cache keys copied exactly from the Python app | Saved model replies stay valid and scores stay comparable. |
| The journal is a plain column, not a system inspector | Next to the sidebar in a narrow window, the system inspector made the app crash. |
| After a database outage the app takes its lock back and continues stopped analyses | Otherwise a second copy could open and pay for the same analyses again. |
| The name of a backup says its database, time and number of analyses | There is no second record that could disagree with the files. A copy with more analyses than the newest is never removed. |
| The scoreboard counts each market once and gives no verdict below 30 markets | Repeated runs on one market are not new evidence, and a few results are mostly luck. |
| "Worth researching" shows its rule and gives no score | A score would look like a forecast. The rule is a fixed filter that anyone can check. |
| All keys are in one Keychain item | After each new build, macOS asks for the password once per item. |
| Without `DATABASE_URL` the app stops with a message | A default address could be the wrong database. |

## Tests

The Rust tests create and remove their own databases on the PostgreSQL server at port 5433. `INTELLIBOT_TEST_SERVER` names another server. No test needs a key or calls an outside service. GitHub runs `make test` and builds the app for every pull request.

`crates/engine/saved` holds a small database of invented analyses and the 87 answers that the Python app gave from it on December 29, 2026. A test compares every report, ledger, progress, list and scoreboard answer with them. When an answer changes on purpose, store the new ones and say why in the commit:

```sh
cd native && SAVE_ANSWERS=1 cargo test -p ib-engine saved_answers
```

Homebrew does not add its Rust to the path. To use `cargo` yourself, run `export PATH=/opt/homebrew/opt/rustup/bin:$PATH` first.

### Try a change in the window

`make demo` answers five markets in full, so every screen can be checked without keys. Its files are in `native/build/demo`, and its database is `intellibot_demo`. It can run next to your own copy. While it is open, this ends four of the five markets:

```sh
curl -X POST http://127.0.0.1:8765/resolve
```

**Scoreboard > Check for Resolutions** then scores them. To start over, quit the demo and remove its database with `/opt/homebrew/opt/postgresql@16/bin/dropdb -h /tmp -p 5433 intellibot_demo`.

### Not checked in the window

- Typing a key in Settings, then **Quit and Reopen**. The Keychain code passed a direct test with made-up values.
- Links that open in the browser, right-click menus and VoiceOver.
- Reading values off the chart with the pointer, the list of trusted posts, and the notice for a market from a saved snapshot.

## Known limits

- The page reader can miss text on complex web pages.
- It gives up on pages over 10 MB or slower than 20 seconds.
- The app ignores the Mac's own proxy settings and uses one proxy for http and https.
