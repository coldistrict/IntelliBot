import SwiftUI

/// Trending markets with a price chart, and the latest analyses.
struct OverviewScreen: View {
    let engine: Engine
    @Environment(AppModel.self) private var app
    @State private var trending = Loader<[Market]>()
    @State private var recent = Loader<AnalysisList>()
    @State private var backup = Loader<Backup>()
    @State private var chosen: String?
    @State private var typed = ""

    var body: some View {
        GeometryReader { space in
            Page(width: 1240) {
                if let problem = backup.value?.problem {
                    Notice(text: problem, tone: .caution) { await loadBackup("backup.run") }
                }
                markets(isWide: space.size.width > 820)
                analyses
            }
        }
        .navigationTitle("Overview")
        .navigationSubtitle(state)
        .searching($typed, prompt: "Search markets")
        .onSubmit(of: .search) { app.showMarkets(searching: typed) }
        .refreshing("markets", every: 60, loadMarkets)
        .refreshing("analyses", every: 15, loadAnalyses)
        .refreshing("backup", every: 60) { await loadBackup("backup.status") }
    }

    private var state: String {
        guard let time = trending.updated?.formatted(date: .omitted, time: .shortened) else {
            return trending.problem == nil ? "Connecting" : "Market feed offline"
        }
        return trending.problem == nil ? "Live · \(time)" : "Last prices from \(time)"
    }

    private func loadMarkets() async {
        await trending.load {
            let list: MarketList = try await engine.call("markets.discover", ["view": "trending", "limit": 40])
            return featured(list.items)
        }
    }

    private func loadBackup(_ method: String) async { await backup.load { try await engine.call(method) } }

    private func loadAnalyses() async {
        await recent.load { try await engine.call("analyses.list", ["limit": 6]) }
    }

    @ViewBuilder private func markets(isWide: Bool) -> some View {
        if let problem = trending.problem { Notice(text: "The market feed is unavailable. \(problem)", retry: loadMarkets) }
        if let items = trending.value, let market = items.first(where: { $0.id == chosen }) ?? items.first {
            if isWide {
                HStack(alignment: .top, spacing: 18) {
                    spotlight(market)
                    list(items, market).frame(width: 330)
                }
            } else {
                spotlight(market)
                list(items, market)
            }
        } else if trending.value != nil {
            Card("No trending markets") {
                Text("Browse all open markets or start with your own question.").foregroundStyle(.secondary)
                Button("Browse Markets") { app.showMarkets() }
            }
        } else if trending.problem == nil {
            Card { ProgressView().frame(maxWidth: .infinity, minHeight: 340) }
        }
    }

    private func spotlight(_ market: Market) -> some View {
        Card {
            HStack(spacing: 12) {
                MarketImage(address: market.image, size: 44)
                Text(market.title).font(.title3.weight(.semibold)).lineLimit(2).accessibilityAddTraits(.isHeader)
                Spacer()
                SaveButton(market: market.bookmark).labelStyle(.iconOnly).buttonStyle(.borderless)
            }
            PriceChart(market: market, engine: engine, updated: trending.updated)
            Divider()
            HStack(alignment: .bottom) {
                Columns(minimum: 90) {
                    Figure("Volume 24h", Format.shortMoney(market.volume24H))
                    Figure("Liquidity", Format.shortMoney(market.liquidity))
                    Figure("Ends", Format.day(market.expiryAt))
                }
                Button("Open Market") { app.open(.market(market.id)) }
            }
        }
    }

    private func list(_ items: [Market], _ current: Market) -> some View {
        Card {
            HStack {
                Text("Trending markets").font(.headline).accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Show All") { app.showMarkets() }.buttonStyle(.link)
            }
            VStack(spacing: 2) {
                ForEach(items) { market in
                    let isShown = market.id == current.id
                    Button { chosen = market.id } label: {
                        HStack(spacing: 10) {
                            MarketImage(address: market.image)
                            Text(market.title).lineLimit(2).multilineTextAlignment(.leading)
                            Spacer(minLength: 6)
                            VStack(alignment: .trailing, spacing: 2) {
                                Text(Format.percent(market.yes)).fontWeight(.semibold).monospacedDigit()
                                PriceChange(value: market.change24H).font(.caption)
                            }
                        }
                        .padding(8)
                        .frame(minHeight: 58)
                        .background(isShown ? Color.accentColor.opacity(0.14) : .clear, in: .rect(cornerRadius: 8))
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(isShown ? .isSelected : [])
                    .contextMenu { Button("Open Market") { app.open(.market(market.id)) } }
                    .help("Show the price history")
                }
            }
            .padding(.horizontal, -8)
        }
    }

    private var analyses: some View {
        Card {
            HStack {
                Text("Recent analyses").font(.headline).accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Show All") { app.destination = .history }.buttonStyle(.link)
            }
            if let problem = recent.problem { Notice(text: "The research history is unavailable. \(problem)", retry: loadAnalyses) }
            if let items = recent.value?.items {
                if items.isEmpty {
                    Placeholder(title: "No analyses yet", note: "Open a market or write a claim to start your first analysis.")
                    Button("New Analysis") { app.destination = .newAnalysis }
                }
                VStack(spacing: 0) {
                    ForEach(items) { item in
                        if item.id != items.first?.id { Divider() }
                        Button { app.open(.analysis(item.id)) } label: { AnalysisRow(item: item) }.buttonStyle(.plain)
                    }
                }
            } else if recent.problem == nil {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
    }
}

private struct AnalysisRow: View {
    let item: AnalysisSummary

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: (item.templateSelected ?? .general).symbol).foregroundStyle(.tint).frame(width: 22)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title).fontWeight(.medium).lineLimit(1)
                Text("\(item.note) · \(Format.day(item.updatedAt))").font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 8)
            if !item.isInvalid, let yes = item.forecastYes {
                Text("\(Format.percent(yes)) Yes").fontWeight(.semibold).monospacedDigit().help("The model’s forecast")
            }
            Badge(item.statusText, item.statusTone).frame(width: 92, alignment: .leading)
            Image(systemName: "chevron.right").font(.caption).foregroundStyle(.tertiary)
        }
        .padding(.vertical, 9)
        .contentShape(.rect)
        .help(item.title)
    }
}
