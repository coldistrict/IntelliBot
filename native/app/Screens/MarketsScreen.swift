import SwiftUI

/// Live Polymarket markets: views, search, filters and saved markets.
struct MarketsScreen: View {
    let engine: Engine
    @Environment(AppModel.self) private var app
    @State private var selection: String?
    @State private var showsSettings = false
    @State private var isWide = true
    @State private var starting: String?
    @State private var problem: String?

    private var markets: MarketBrowser { app.markets }

    var body: some View {
        @Bindable var markets = markets
        VStack(spacing: 0) {
            bar
            Divider()
            if let problem { Notice(text: "The analysis could not start. \(problem)").padding(12) }
            if markets.showsSaved { saved } else { live }
        }
        .noticesRoom($isWide, from: 840)
        .navigationTitle("Markets")
        .navigationSubtitle(subtitle)
        .searching($markets.typed, prompt: "Search markets")
        .onSubmit(of: .search) { markets.show(markets.view, searching: markets.typed) }
        .onChange(of: markets.typed) { if markets.typed.isEmpty, !markets.query.isEmpty { markets.show(markets.view) } }
        .task(id: markets.question) { await markets.load(fetch) }
        .task(id: app.reloads) { if app.reloads > 0 { await reload() } }
    }

    private var subtitle: String {
        if markets.showsSaved { return Format.count(app.bookmarks.all.count, "saved market") }
        return markets.note
    }

    private var bar: some View {
        @Bindable var markets = markets
        return HStack(spacing: 12) {
            Picker("View", selection: Binding { markets.query.isEmpty ? markets.view : nil } set: { if let view = $0 { markets.show(view) } }) {
                if !markets.query.isEmpty { Text("Search results").tag(MarketBrowser.View?.none) }
                ForEach(MarketBrowser.View.allCases) { Text($0.title).tag(MarketBrowser.View?.some($0)) }
            }
            .fixedSize()
            if markets.showsWorthResearching {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 6) { topics }.toggleStyle(.button)
                    Menu("Topics") { topics }.fixedSize()
                }
                Spacer()
            } else if !markets.showsSaved {
                Picker("Show", selection: $markets.filter) {
                    ForEach(MarketBrowser.Filter.allCases) { Text(markets.items.isEmpty ? $0.title : "\($0.title)  \(markets.rows($0).count)").tag($0) }
                }
                .pickerStyle(.segmented)
                .fixedSize()
                Spacer()
                Button { showsSettings.toggle() } label: {
                    ViewThatFits {
                        Text("Return Settings…")
                        Label("Return Settings…", systemImage: "slider.horizontal.3").labelStyle(.iconOnly)
                    }
                }
                .help("The rule for a higher chance")
                    .popover(isPresented: $showsSettings, arrowEdge: .bottom) { ReturnSettingsForm(settings: $markets.settings) }
            } else {
                Spacer()
            }
        }
        .labelsHidden()
        .padding(12)
    }

    private var topics: some View {
        ForEach(MarketBrowser.Topic.allCases) { topic in
            Toggle(topic.title, isOn: Binding { markets.topics.contains(topic) } set: { isOn in
                if isOn { markets.topics.insert(topic) } else { markets.topics.remove(topic) }
            })
        }
    }

    @ViewBuilder private var live: some View {
        let rows = markets.rows(markets.filter)
        if let problem = markets.problem, !markets.items.isEmpty {
            Notice(text: problem) { if markets.next == nil { await reload() } else { await markets.loadMore(fetch) } }.padding(12)
        }
        if markets.items.isEmpty, markets.isLoading || markets.problem != nil {
            LoadState(problem: markets.problem, title: "Markets cannot be loaded", retry: reload)
        } else if rows.isEmpty {
            ContentUnavailableView {
                Label("No Markets", systemImage: "tray")
            } description: {
                Text(!markets.items.isEmpty ? "No loaded market matches this filter."
                    : markets.next != nil ? "No Yes/No markets found yet. Load more to keep looking."
                    : markets.showsWorthResearching && markets.topics.isEmpty ? "Choose at least one topic." : "No markets matched this view.")
            } actions: {
                if !markets.items.isEmpty { Button("Clear Filter") { markets.filter = .all } }
                if markets.next != nil { more }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            table(rows)
            Divider()
            HStack {
                Text(footer).foregroundStyle(.secondary).lineLimit(2)
                Spacer()
                if markets.next != nil { more }
            }
            .padding(10)
        }
    }

    private var footer: String {
        if markets.showsWorthResearching {
            return "Ends in 3 to 30 days, Yes between 10% and 90%, spread up to 5 points, at least $5,000 in liquidity, not analyzed yet. One market per event."
        }
        return markets.view == .closingSoon && markets.query.isEmpty ? "Starts with markets closing at least two days from now."
            : "Double-click a market for prices and rules."
    }

    private var more: some View {
        Button(markets.isLoading ? "Loading…" : "Load More") { Task { await markets.loadMore(fetch) } }.disabled(markets.isLoading)
    }

    private func fetch(_ question: [String: Parameter?]) async throws -> MarketList {
        try await engine.call("markets.discover", question)
    }

    private func reload() async { await markets.load(again: true, fetch) }

    private func table(_ rows: [MarketBrowser.Row]) -> some View {
        Table(rows, selection: $selection) {
            TableColumn("Market") { row in
                HStack(spacing: 10) {
                    MarketImage(address: row.market.image)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(row.market.title).fontWeight(.medium).lineLimit(2)
                        note(row)
                    }
                }
                .padding(.vertical, 4)
                .help(row.market.title)
            }
            .width(min: 230)
            TableColumn("Yes") { Text(Format.percent($0.market.yes)).fontWeight(.semibold).monospacedDigit() }.width(54)
            TableColumn("24h") { PriceChange(value: $0.market.change24H) }.width(66)
            if isWide {
                TableColumn("Volume 24h") { Text(Format.shortMoney($0.market.volume24H)).foregroundStyle(.secondary).monospacedDigit() }.width(76)
                TableColumn("Liquidity") { Text(Format.shortMoney($0.market.liquidity)).foregroundStyle(.secondary).monospacedDigit() }.width(64)
            }
            TableColumn("Ends") { Text(Format.day($0.market.expiryAt)).foregroundStyle(.secondary) }.width(88)
            TableColumn("") { row in
                HStack(spacing: 8) {
                    SaveButton(market: row.market.bookmark).labelStyle(.iconOnly).buttonStyle(.borderless)
                    Button(starting == row.id ? "Starting…" : row.market.isAnalyzed ? "Reanalyze" : "Analyze") { analyze(row.market) }
                        .controlSize(.small)
                        .help("Start an analysis. It uses your providers and may be charged.")
                        .disabled(starting != nil || !row.market.isActive)
                }
            }
            .width(116)
        }
        .contextMenu(forSelectionType: String.self) { ids in
            if let row = rows.first(where: { ids.contains($0.id) }) {
                Button("Open Market") { app.open(.market(row.id)) }
                SaveButton(market: row.market.bookmark).labelStyle(.titleOnly)
                if let url = webAddress(row.market.url) { Link("Open on Polymarket", destination: url) }
            }
        } primaryAction: { ids in
            if let id = ids.first { app.open(.market(id)) }
        }
    }

    private func note(_ row: MarketBrowser.Row) -> some View {
        HStack(spacing: 8) {
            if let category = row.market.category { Text(category).foregroundStyle(.secondary) }
            if markets.showsWorthResearching, let ending = row.market.ending() { Text(ending).foregroundStyle(.secondary) }
            if !markets.showsWorthResearching, row.result.qualifies, let side = row.result.side {
                Text(markets.filter == .higherChance ? "\(side.title) pays \(Format.money(row.result.profit)) on \(Format.shortMoney(row.result.maximumLoss))"
                    : "Higher chance: \(side.title)")
                    .foregroundStyle(Tone.caution.textColor)
            }
            switch row.market.researchEdgeSignal.status {
            case .favorable: Text("Research edge").foregroundStyle(Tone.good.textColor)
            case .noEdge: Text("No research edge").foregroundStyle(.secondary)
            case .needsAnalysis: EmptyView()
            }
        }
        .font(.caption)
        .lineLimit(1)
        .help(row.market.isAnalyzed ? row.market.researchEdgeSignal.reason : "")
    }

    @ViewBuilder private var saved: some View {
        if app.bookmarks.all.isEmpty {
            ContentUnavailableView("No Saved Markets", systemImage: "bookmark",
                description: Text("Use the bookmark on any market to save it on this Mac."))
        } else {
            List(app.bookmarks.all, selection: $selection) { market in
                HStack(spacing: 10) {
                    MarketImage(address: market.image)
                    Text(market.title).fontWeight(.medium)
                    Spacer()
                    SaveButton(market: market).labelStyle(.iconOnly).buttonStyle(.borderless)
                }
                .padding(.vertical, 4)
            }
            .contextMenu(forSelectionType: String.self) { ids in
                if let id = ids.first { Button("Open Market") { app.open(.market(id)) } }
            } primaryAction: { ids in
                if let id = ids.first { app.open(.market(id)) }
            }
        }
    }

    private func analyze(_ market: Market) {
        (starting, problem) = (market.id, nil)
        Task {
            do { try await app.analyze(market) } catch { problem = error.localizedDescription }
            starting = nil
        }
    }
}

private struct ReturnSettingsForm: View {
    @Binding var settings: ReturnSettings

    var body: some View {
        Form {
            field("Stake ($)", $settings.stake, 1...1_000_000)
            field("Minimum implied chance (%)", Binding { settings.minimumChance * 100 } set: { settings.minimumChance = $0 / 100 }, 50...99.9)
            field("Minimum estimated profit ($)", $settings.minimumProfit, 0...1_000_000)
            Text("A higher-chance match uses the midpoint, the best ask, a spread of at most 5 points and a 1% execution allowance. You could lose the entire stake.")
                .font(.callout).foregroundStyle(.secondary)
                .frame(width: 300, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(18)
    }

    /// A value outside the limits becomes the nearest allowed one.
    private func field(_ label: String, _ value: Binding<Double>, _ limits: ClosedRange<Double>) -> some View {
        TextField(label, value: Binding { value.wrappedValue } set: { value.wrappedValue = min(max($0, limits.lowerBound), limits.upperBound) },
            format: .number.precision(.fractionLength(0...2)).grouping(.never))
            .multilineTextAlignment(.trailing)
            .frame(width: 300)
    }
}
