import Foundation
import Testing

@MainActor @Suite struct BrowserTests {
    private struct Offline: Error {}
    private let browser = MarketBrowser()

    private func page(_ ids: String..., next: String? = nil) throws -> MarketList {
        MarketList(items: try ids.map { try Sample.market(["polymarket_id": $0]) }, nextCursor: next)
    }

    @Test func addsTheNextPageWithoutRepeating() async throws {
        await browser.load { _ in try page("1", "2", next: "a") }
        #expect(browser.note == "2+ markets loaded")
        await browser.loadMore { question in
            #expect(question["cursor"] == .text("a"))
            return try page("2", "3")
        }
        #expect(browser.items.map(\.id) == ["1", "2", "3"])
        #expect(browser.next == nil)
        await browser.loadMore { _ in Issue.record("There is no other page."); throw Offline() }
    }

    @Test func keepsThePagesWhenTheNextOneFails() async throws {
        await browser.load { _ in try page("1", next: "a") }
        await browser.loadMore { _ in throw Offline() }
        #expect(browser.problem != nil)
        #expect(browser.items.count == 1)
        #expect(browser.next == "a", "so that the same page can be asked for again")
    }

    @Test func asksOnlyWhenTheQuestionChanges() async throws {
        var questions: [[String: Parameter?]] = []
        func fetch(_ question: [String: Parameter?]) throws -> MarketList {
            questions.append(question)
            return try page("1")
        }
        await browser.load(fetch)
        await browser.load(fetch)
        #expect(questions.count == 1, "Back shows the same list.")
        await browser.load(again: true, fetch)
        browser.show(.trending, searching: "  the fed ")
        await browser.load(fetch)
        #expect(questions.count == 3)
        #expect(questions[2]["q"] == .text("the fed"))
        #expect(questions[2]["view"] == .text("trending"))
        #expect(browser.note == "Results for “the fed” · 1 market loaded")
    }

    @Test func ignoresAnAnswerToAnEarlierQuestion() async throws {
        await browser.load { _ in
            browser.show(.newest)
            await browser.load { _ in try page("new") }
            return try page("old")
        }
        #expect(browser.items.map(\.id) == ["new"])
        #expect(!browser.isLoading)
    }

    @Test func neverSearchesSavedMarkets() async {
        browser.show(.saved)
        #expect(browser.showsSaved)
        await browser.load { _ in Issue.record("Saved markets need no request."); throw Offline() }
        browser.show(.saved, searching: "fed")
        #expect(browser.view == .trending)
        #expect(!browser.showsSaved)
    }

    @Test func asksAgainWhenTheTopicsChange() async throws {
        var topics: [Parameter?] = []
        func fetch(_ question: [String: Parameter?]) throws -> MarketList {
            topics.append(question["topics"] ?? nil)
            return try page("1")
        }
        browser.show(.worthResearching)
        await browser.load(fetch)
        browser.topics = [.politics, .culture, .economy]
        await browser.load(fetch)
        browser.show(.trending)
        await browser.load(fetch)
        browser.show(.worthResearching, searching: "fed")
        await browser.load(fetch)
        #expect(topics == [.text("economy,tech,world,politics"), .text("economy,politics,culture"), nil, nil])
    }

    @Test func remembersTheTopics() throws {
        let storage = try #require(UserDefaults(suiteName: "IntelliBotTests"))
        defer { storage.removePersistentDomain(forName: "IntelliBotTests") }
        MarketBrowser(storage: storage).topics = [.world]
        #expect(MarketBrowser(storage: storage).topics == [.world])
        MarketBrowser(storage: storage).topics = []
        #expect(MarketBrowser(storage: storage).topics.isEmpty)
    }

    @Test func filtersWhatIsLoaded() async throws {
        await browser.load { _ in
            var list = try page("1", "2")
            list.items[1].researchEdgeSignal.status = .favorable
            return list
        }
        browser.filter = .edge
        #expect(browser.rows(.edge).map(\.id) == ["2"])
        #expect(browser.note == "1 matching of 2 loaded")
        browser.show(.popular)
        #expect(browser.filter == .all)
    }
}
