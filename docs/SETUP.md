# Setup, privacy and costs

IntelliBot runs on an Apple silicon Mac with macOS 15 or newer. It needs a PostgreSQL 16 server on the same Mac and uses your own keys for the research services.

To look around first, `make demo` opens the app with invented markets and model replies. It needs steps 1 and 2 below, but no keys and no settings file.

## Install

1. **Tools.** Install Apple's command line tools with `xcode-select --install`, then Rust and PostgreSQL with [Homebrew](https://brew.sh):

   ```sh
   brew install rustup postgresql@16
   /opt/homebrew/opt/rustup/bin/rustup default stable
   ```

2. **Database.** In `/opt/homebrew/var/postgresql@16/postgresql.conf`, set these three lines. The port keeps clear of any other PostgreSQL. The last line makes macOS write every save to the disk itself.

   ```conf
   port = 5433
   timezone = 'UTC'
   wal_sync_method = fsync_writethrough
   ```

   Then start the server, now and at every login, and create an empty database. IntelliBot creates its own tables.

   ```sh
   brew services start postgresql@16
   /opt/homebrew/opt/postgresql@16/bin/createdb -h /tmp -p 5433 intellibot
   ```

3. **Settings file.** From the project folder, copy the example and replace `YOU` with your Mac user name (`whoami` shows it).

   ```sh
   mkdir -p ~/Library/Application\ Support/IntelliBot
   cp -n settings.env.example ~/Library/Application\ Support/IntelliBot/settings.env
   open -e ~/Library/Application\ Support/IntelliBot/settings.env
   ```

4. **The app.** This builds it and puts it in `~/Applications`:

   ```sh
   make install
   ```

5. **Keys.** Open IntelliBot, choose **IntelliBot > Settings**, enter your keys and use **Quit and Reopen**. **Check Keys** under **Providers** tests them without a charge. Browsing markets needs no key.

### Updates

Quit IntelliBot, get the new code, run `make install` and open the app again. macOS then asks for your Mac password once, to read your saved keys. Choose **Always Allow**. The app is signed on your Mac without a developer certificate, so macOS treats each build as a new program. The first update from a version that kept each key separately still asks once per key.

### If something goes wrong

- **The database is not running.** Run `brew services start postgresql@16`, then choose **Try Again**.
- **`DATABASE_URL` is missing.** The settings file from step 3 is absent or in another place.
- **Anything else.** **Show Log** opens `~/Library/Logs/IntelliBot-native.log`.

## Backups

While the app is open it copies the database once a day to `~/Library/Application Support/IntelliBot/backups/daily` and keeps the last 14 copies. **Settings > Backup** shows the last one and can add a second folder, such as iCloud Drive or another disk. A copy holds no API keys and no saved markets, which are bookmarks in the app's preferences.

To restore a copy, quit the app and put it in a new database, so that nothing is overwritten:

```sh
/opt/homebrew/opt/postgresql@16/bin/createdb -h /tmp -p 5433 intellibot_restored
/opt/homebrew/opt/postgresql@16/bin/pg_restore -h /tmp -p 5433 --exit-on-error -d intellibot_restored "path/to/the copy.dump"
```

Then change the database name in `DATABASE_URL`. Keep the table owners (no `--no-owner`). Otherwise the app cannot read the tables and reports an unknown database version.

## What leaves your Mac

Your research, journal and model replies stay in the database on your Mac. The app has no account, no web server and no usage tracking. It sends questions, market rules, source passages and facts to the services you give a key for, so keep private information out of your claims.

| Service | Key | Used for |
| --- | --- | --- |
| Polymarket | none | Markets, prices, images and outcomes. Searches and **Preview Market Matches** send your text. |
| Tavily | `TAVILY_API_KEY` | Web and news search. |
| OpenAI | `OPENAI_API_KEY` | Reading the rules, extracting and checking facts, judging evidence, the summary and the blind read. |
| xAI | `XAI_API_KEY` | A second judge of the evidence, and Grok's search on X. Turning off **Include live X intelligence** skips only the search on X. |
| FRED | `FRED_API_KEY` | Economic data for macro policy questions. |
| Websites | none | The app reads the pages that a search found. |

Tavily and OpenAI do most of the work. xAI and FRED are optional. Keys belong in the app's Settings, which keeps them in the Keychain. A key in the settings file works too, but the Keychain comes first.

`OPENAI_ADMIN_API_KEY`, `OPENAI_MONTHLY_BUDGET_USD`, `XAI_MANAGEMENT_API_KEY` and `XAI_TEAM_ID` only add billing figures to Settings.

**Use premium sources** lets results from paywalled publishers into a run. The app does not sign in to any publisher.

## Costs

One analysis makes about a hundred model calls and costs around $0.70 with the default models. Five real ones in December 2026 cost between $0.58 and $0.84. The report shows its own estimate. Running an analysis again costs the same again, except for replies that are still saved.

- **Limits.** An analysis stops at 200 model calls, 500,000 tokens, $5 or 10 minutes, whichever comes first. [`settings.env.example`](../settings.env.example) shows how to change that. Up to six calls run at once, so the last few can pass a limit. Set a spending limit with each provider too.
- **Estimates.** They use the token rates in the settings file. When you change `OPENAI_MODEL`, change its three rates too. The model must support reasoning effort. Search charges are not included.
- **After a stop.** An analysis that was interrupted continues when the app opens again, which can cost money.
- **Outcome checks** ask Polymarket at the start and every hour. They are free. `OUTCOME_REFRESH_ENABLED=false` turns them off, and **Check for Resolutions** still works.
