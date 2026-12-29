import Foundation
import Observation

/// The list of live markets. It lives as long as the app, so Back returns to the same place.
@Observable @MainActor
final class MarketBrowser {
    /// Asks the core for one page.
    typealias Fetch = ([String: Parameter?]) async throws -> MarketList

    enum View: String, CaseIterable, Identifiable {
        case trending, worthResearching = "worth_researching", popular, liquidity, closingSoon = "closing_soon", newest, saved
        var id: Self { self }
        var title: String {
            switch self {
            case .trending: "Trending"
            case .worthResearching: "Worth researching"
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
    /// What the markets worth researching are about.
    enum Topic: String, CaseIterable, Identifiable {
        case economy, tech, world, politics, culture, sports, crypto
        var id: Self { self }
        var title: String { rawValue.capitalized }
        /// News research says little about a match or the price of a coin next week.
        static let usual: Set<Topic> = [.economy, .tech, .world, .politics]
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
    var topics: Set<Topic> { didSet { storage?.set(topics.map(\.rawValue).sorted(), forKey: Self.topicsKey) } }
    private(set) var items: [Market] = []
    private(set) var next: String?
    private(set) var problem: String?
    private(set) var isLoading = false
    private var turn = 0
    private var loaded: [String]?
    private let storage: UserDefaults?
    private static let topicsKey = "researchTopics"

    /// The chosen topics are kept in `storage`.
    init(storage: UserDefaults? = nil) {
        self.storage = storage
        topics = storage?.stringArray(forKey: Self.topicsKey).map { Set($0.compactMap(Topic.init)) } ?? Topic.usual
    }

    private var topicList: String { Topic.allCases.filter(topics.contains).map(\.rawValue).joined(separator: ",") }
    /// Changes when there is something else to load.
    var question: [String] { [view.rawValue, query] + (showsWorthResearching ? [topicList] : []) }

    /// `22 matching of 30 loaded`, under the title of the window.
    var note: String {
        if items.isEmpty { return "" }
        let count = if filter != .all {
            "\(rows(filter).count) matching of \(items.count) loaded"
        } else if next != nil {
            "\(items.count)+ markets loaded"
        } else {
            Format.count(items.count, "market") + " loaded"
        }
        return query.isEmpty ? count : "Results for “\(query)” · \(count)"
    }

    var showsSaved: Bool { view == .saved && query.isEmpty }
    var showsWorthResearching: Bool { view == .worthResearching && query.isEmpty }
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
    func load(again: Bool = false, _ fetch: Fetch) async {
        let question = question
        if showsSaved || (question == loaded && !again) { return }
        if question != loaded { (items, next) = ([], nil) }
        loaded = question
        await page(after: nil, fetch)
    }

    func loadMore(_ fetch: Fetch) async {
        if let next, !isLoading { await page(after: next, fetch) }
    }

    private func page(after cursor: String?, _ fetch: Fetch) async {
        turn += 1
        let mine = turn
        (isLoading, problem) = (true, nil)
        do {
            let page: MarketList = try await fetch([
                "q": query.isEmpty ? nil : .text(query), "view": .text(view.rawValue), "limit": 70,
                "cursor": cursor.map { .text($0) }, "topics": showsWorthResearching ? .text(topicList) : nil,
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
