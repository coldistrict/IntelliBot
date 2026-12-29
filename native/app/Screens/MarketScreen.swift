import SwiftUI

/// One market: price history, rules and what earlier research said.
struct MarketScreen: View {
    let id: String
    let engine: Engine
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    @State private var market = Loader<Market>()
    @State private var history = Loader<AnalysisList>()
    @State private var isStarting = false
    @State private var problem: String?

    var body: some View {
        Group {
            if let market = market.value { page(market) } else {
                LoadState(problem: self.market.problem, title: "Market unavailable", retry: load)
            }
        }
        .navigationTitle(market.value?.title ?? "Market")
        .navigationSubtitle(market.value?.cachedAt == nil ? market.updated.map { "Updated \($0.formatted(date: .omitted, time: .shortened))" } ?? "" : "")
        .toolbar {
            if let market = market.value {
                SaveButton(market: market.bookmark)
                if let url = webAddress(market.url) {
                    Button("Open on Polymarket", systemImage: "safari") { openURL(url) }.help("Open on Polymarket")
                }
            }
        }
        .refreshing(id, every: 60, load)
    }

    private func load() async {
        async let prior: Void = history.load { try await engine.call("analyses.list", ["polymarket_id": .text(id), "limit": 5]) }
        await market.load { try await engine.call("markets.remote", ["polymarket_id": .text(id)]) }
        await prior
    }

    private func page(_ market: Market) -> some View {
        GeometryReader { space in
            Page(width: 1180) {
                if let saved = market.cachedAt {
                    Notice(text: "The live feed is unavailable. This is a saved snapshot from \(Format.day(saved)).", tone: .caution, retry: load)
                } else if let problem = self.market.problem {
                    Notice(text: problem, retry: load)
                }
                HStack(spacing: 14) {
                    MarketImage(address: market.image, size: 52)
                    VStack(alignment: .leading, spacing: 5) {
                        HStack {
                            Badge(market.cachedAt != nil ? "Saved snapshot" : market.isOpen ? "Open" : "Closed", market.isOpen ? .good : .plain)
                            if let category = market.category { Text(category).font(.callout).foregroundStyle(.secondary) }
                        }
                        Text(market.title).font(.title2.weight(.semibold)).textSelection(.enabled).accessibilityAddTraits(.isHeader)
                    }
                }
                if space.size.width > 860 {
                    HStack(alignment: .top, spacing: 18) {
                        VStack(spacing: 18) { chart(market); rules(market) }
                        VStack(spacing: 18) { side(market) }.frame(width: 320)
                    }
                } else {
                    chart(market)
                    side(market)
                    rules(market)
                }
            }
        }
    }

    private func chart(_ market: Market) -> some View {
        Card {
            PriceChart(market: market, engine: engine, updated: self.market.updated)
            Divider()
            Columns(minimum: 100) {
                Figure("No midpoint", Format.percent(market.no))
                Figure("Volume 24h", Format.shortMoney(market.volume24H))
                Figure("Liquidity", Format.shortMoney(market.liquidity))
                Figure("Ends", Format.day(market.expiryAt))
            }
        }
    }

    private func rules(_ market: Market) -> some View {
        Card("Resolution rules") {
            if market.rules.isEmpty { Text("No resolution rules were returned for this market.").foregroundStyle(.secondary) }
            ForEach(market.rules, id: \.self) { Text($0).lineSpacing(3).textSelection(.enabled) }
            WebLink("Open on Polymarket", market.url)
        }
    }

    @ViewBuilder private func side(_ market: Market) -> some View {
        let runs = history.value?.items ?? []
        Card("Market prices") {
            Columns(minimum: 100) {
                Figure("Yes ask", big: Format.percent(market.yesAsk))
                Figure("No ask", big: Format.percent(market.noAsk))
            }
            Text("Spread \(Format.percent(market.spread)) · Market ID \(market.polymarketId)")
                .font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
            if let running = runs.first(where: \.isActive) {
                Button("Open Running Analysis") { app.open(.analysis(running.id)) }.buttonStyle(.borderedProminent)
            } else {
                Button(isStarting ? "Starting…" : market.cachedAt != nil ? "Live Prices Unavailable" : market.isOpen ? "Analyze This Market" : "Market Closed") { analyze(market) }
                    .buttonStyle(.borderedProminent)
                    .disabled(!market.isOpen || isStarting || (history.value == nil && history.problem == nil))
                if market.isOpen { Text("An analysis uses your providers and may be charged.").font(.caption).foregroundStyle(.secondary) }
            }
            if let problem { Notice(text: problem) }
        }
        if history.problem != nil, runs.isEmpty {
            Notice(text: "Earlier research on this market could not be loaded.", tone: .caution, retry: load)
        }
        if !runs.isEmpty {
            Card("Already analyzed") {
                ForEach(runs) { run in
                    Button { app.open(.analysis(run.id)) } label: {
                        HStack {
                            Text(Format.day(run.updatedAt))
                            Spacer()
                            Badge(run.statusText, run.statusTone)
                            Image(systemName: "chevron.right").font(.caption).foregroundStyle(.tertiary)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        if market.cachedAt == nil { Card { EdgeSignalView(signal: market.researchEdgeSignal) } }
        if market.isOpen {
            Card { HighChanceReturnView(result: HighChanceReturn(market, app.markets.settings), settings: app.markets.settings) }
        }
    }

    private func analyze(_ market: Market) {
        (isStarting, problem) = (true, nil)
        Task {
            do { try await app.analyze(market) } catch { problem = error.localizedDescription }
            isStarting = false
        }
    }
}
