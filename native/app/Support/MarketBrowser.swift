import Observation

/// The list of live markets. It lives as long as the app, so Back returns to the same place.
@Observable @MainActor
final class MarketBrowser {
    enum View: String, CaseIterable, Identifiable {
        case trending, popular, liquidity, closingSoon = "closing_soon", newest, saved
        var id: Self { self }
        var title: String {
            switch self {
            case .trending: "Trending"
            case .popular: "Popular"
            case .liquidity: "High liquidity"
            case .closingSoon: "Closing soon"
            case .newest: "New"
            case .saved: "Saved"
            }
        }
    }
    enum Filter: String, CaseIterable, Identifiable {
        case all, higherChance, edge
        var id: Self { self }
        var title: String {
            switch self {
            case .all: "All markets"
            case .higherChance: "Higher chance"
            case .edge: "Research edge"
            }
        }
    }
    struct Row: Identifiable {
        var market: Market
        var result: HighChanceReturn
        var id: String { market.id }
    }

    private(set) var view = View.trending
    private(set) var query = ""
    var typed = ""
    var filter = Filter.all
    var settings = ReturnSettings()
    private(set) var items: [Market] = []
    private(set) var next: String?
    private(set) var problem: String?
    private(set) var isLoading = false
    private var turn = 0
    private var loaded: [String]?

    var showsSaved: Bool { view == .saved && query.isEmpty }
    var rows: [Row] { items.map { Row(market: $0, result: HighChanceReturn($0, settings)) } }

    func rows(_ filter: Filter) -> [Row] {
        switch filter {
        case .all: rows
        case .higherChance: rows.filter(\.result.qualifies)
        case .edge: rows.filter { $0.market.researchEdgeSignal.status == .favorable }
        }
    }

    /// Show a view or the results of a search. Saved markets cannot be searched.
    func show(_ view: View, searching text: String = "") {
        query = String(text.prefix(200)).trimmingCharacters(in: .whitespaces)
        self.view = view == .saved && !query.isEmpty ? .trending : view
        typed = query
        filter = .all
    }

    /// Load the first page, unless it is on screen already.
    func load(_ engine: Engine, again: Bool = false) async {
        let question = [view.rawValue, query]
        if showsSaved || (question == loaded && !again) { return }
        if question != loaded { (items, next) = ([], nil) }
        loaded = question
        await page(engine, after: nil)
    }

    func loadMore(_ engine: Engine) async {
        if let next, !isLoading { await page(engine, after: next) }
    }

    private func page(_ engine: Engine, after cursor: String?) async {
        turn += 1
        let mine = turn
        (isLoading, problem) = (true, nil)
        do {
            let page: MarketList = try await engine.call("markets.discover", [
                "q": query.isEmpty ? nil : .text(query), "view": .text(view.rawValue), "limit": 70,
                "cursor": cursor.map { .text($0) },
            ])
            guard mine == turn else { return }
            var seen = Set(cursor == nil ? [] : items.map(\.id))
            items = (cursor == nil ? [] : items) + page.items.filter { seen.insert($0.id).inserted }
            next = page.nextCursor
        } catch {
            guard mine == turn else { return }
            problem = error.localizedDescription
        }
        isLoading = false
    }
}
