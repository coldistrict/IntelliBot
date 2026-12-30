# IntelliBot

IntelliBot is a Mac app that researches Yes/No questions from [Polymarket](https://polymarket.com). Pick a market or type a question in your own words, and it looks for the matching market. It reads sources, gives its own probability and shows which evidence moved it. Once the market resolves, it scores that forecast against the original price.

It never trades. It cannot connect a wallet or place orders.

> Will the Aurora Line open by June 30?

![The Overview with the Aurora Line at 54% Yes, its price over the past week and four other markets](docs/images/overview.jpg)

*The pictures show the real app with invented markets, sources and model replies. `make demo` opens the same ones on your Mac.*

## Why 61.8% Yes can still mean “No edge”

The first passenger train is scheduled for June 18. Inspectors found a signal fault and require another safety test. Only regular passenger service counts under the market rules.

The market says 54%, halfway between the 53¢ bid and the 55¢ ask. IntelliBot starts there. The timetable carries more weight than the report of the fault, and that moves its forecast to **61.8%**. A separate **blind read**, made without seeing the price, gives 67%. It never changes the forecast.

![The top of the report with the 61.8% forecast, the 7.8-point difference from the market, the blind read, the range and No edge](docs/images/forecast.jpg)

The **7.8 points** are only the difference from the market. To lean Yes, IntelliBot compares the low end of its range with the asking price plus two points. The low end is 48.2%, below the 57% it would need. So the answer is **No edge**. **Calculation** shows every source, weight and step.

A web search for a market mostly finds the market itself, copied by other sites. IntelliBot leaves out pages that repeat its price or publish their own forecast, so that its evidence comes from reporting, official sites and data. A report without any such source says so.

Few facts settle a question. Most only make one answer more likely, such as the latest inflation figure or a champion's record. Those count as **indications**, with less weight than proof. IntelliBot takes the date of a story from the page itself. Older pages rank lower, and the models are told to ignore a price without a date. What happened before the period of the question proves nothing.

[How research works](docs/manual-analysis-strategy.md) · [Source quality](docs/SOURCE_POLICY.md) · [Blind read](docs/BLIND_READ.md) · [Price comparisons](docs/EDGE_THESIS.md) · [Deadlines and market reaction](docs/HORIZON_POLICY.md)

## Find a question

Not sure what to ask? **Markets > Worth researching** lists open questions that end in 3 to 30 days, stand between 10% and 90% and trade at a narrow spread. You choose the topics. It is a fixed filter and says nothing about who is right.

## Check the outcome

In this example the line opened on time. The forecast gets a Brier score of **0.1461** and the original market price **0.2116**. Lower is better.

Across the four resolved examples the market did slightly better. Four results are mostly luck, so the Scoreboard gives no verdict before 30 markets. Each market counts once, with its first forecast. The **Journal** next to a report keeps your own estimate and decision, and scores them too.

## Try it

You need an Apple silicon Mac with macOS 15 or newer, [Homebrew](https://brew.sh) and Apple's command line tools (`xcode-select --install`).

```sh
git clone https://github.com/coldistrict/IntelliBot.git
cd IntelliBot
brew install rustup postgresql@16
/opt/homebrew/opt/rustup/bin/rustup default stable
```

Set the database's port as in [step 2 of the setup guide](docs/SETUP.md#install), then open the demo. It needs no keys and costs nothing.

```sh
make demo
```

## Use it for real

Follow the [setup guide](docs/SETUP.md). In short: create a database, copy [`settings.env.example`](settings.env.example), run `make install` and enter your keys in the app's Settings.

- **Without keys** you can browse markets, prices and outcomes.
- **For analyses** you need keys from Tavily and OpenAI. xAI and FRED are optional.
- **Costs.** One analysis costs around $0.70 in model use. Each has a limit of $5, 200 calls and 10 minutes.
- **Privacy.** Your research stays in a database on your Mac, and keys stay in the Keychain. Questions and evidence go to the services you give a key for.
- **Backups** are made once a day while the app is open. A second copy can go to iCloud Drive or another disk.

[Setup, privacy and costs](docs/SETUP.md) · [How the app is built](docs/DEVELOPMENT.md)

## Change it

The core is written in Rust and the screens in Swift, both in [`native/`](native). The tests need PostgreSQL but no keys.

```sh
make test
```
