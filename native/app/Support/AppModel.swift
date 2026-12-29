import AppKit
import Observation

/// The places in the sidebar.
enum Destination: String, CaseIterable, Identifiable {
    case overview = "Overview", markets = "Markets", history = "History", scoreboard = "Scoreboard"
    case newAnalysis = "New Analysis"

    var id: Self { self }
    var symbol: String {
        switch self {
        case .overview: "square.grid.2x2"
        case .markets: "chart.xyaxis.line"
        case .history: "clock.arrow.circlepath"
        case .scoreboard: "chart.bar"
        case .newAnalysis: "plus.circle"
        }
    }
}

/// A screen opened from a list.
enum Route: Hashable {
    case analysis(Int)
    case market(String)
}

/// Where the user is, and the core once it runs.
@Observable @MainActor
final class AppModel {
    enum Phase {
        case starting
        case failed(String)
        case ready(Engine)
    }

    private(set) var phase = Phase.starting
    /// Why the database cannot be used, when it stopped while the app was open.
    private(set) var outage: String?
    private(set) var running = 0
    /// Changes when every visible screen should load again.
    private(set) var reloads = 0
    /// Changes when the user asks for the search field.
    private(set) var searches = 0

    var destination = Destination.overview {
        didSet { if destination != oldValue { path = [] } }
    }
    var path: [Route] = []
    var draft = AnalysisDraft()
    let markets = MarketBrowser(storage: .standard)
    let bookmarks = Bookmarks()

    /// Open the app again after this quit, so that it uses new keys.
    @ObservationIgnored var reopens = false

    var engine: Engine? { if case .ready(let engine) = phase { engine } else { nil } }

    static let log = ProcessInfo.processInfo.environment["INTELLIBOT_LOG"].map(URL.init(fileURLWithPath:))
        ?? FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Logs/IntelliBot-native.log")

    /// The settings file: one kept for the app, or else the project's `.env`.
    private static var environmentFile: String? {
        if let path = ProcessInfo.processInfo.environment["INTELLIBOT_ENV_FILE"] { return path }
        let own = URL.applicationSupportDirectory.appending(path: "IntelliBot/settings.env").path
        if FileManager.default.fileExists(atPath: own) { return own }
        return (Bundle.main.infoDictionary?["ProjectFolder"] as? String).map { $0 + "/.env" }
    }

    private static let secondBackupKey = "secondBackupFolder"

    /// Where the daily copies of the database go.
    private static var backupFolders: [String: String] {
        let folder = ProcessInfo.processInfo.environment["INTELLIBOT_BACKUPS"]
            ?? URL.applicationSupportDirectory.appending(path: "IntelliBot/backups/daily").path
        return ["BACKUP_FOLDER": folder, "SECOND_BACKUP_FOLDER": UserDefaults.standard.string(forKey: secondBackupKey) ?? ""]
    }

    /// Also keep a copy in another folder, or stop that with `nil`.
    func setSecondBackupFolder(_ folder: URL?) async throws -> Backup? {
        UserDefaults.standard.set(folder?.path, forKey: Self.secondBackupKey)
        return try await engine?.call("backup.second_folder", ["folder": folder.map { .text($0.path) }])
    }

    func start() async {
        phase = .starting
        do {
            let values = Keys.all().merging(Self.backupFolders) { key, _ in key }
            phase = .ready(try await Engine.open(environmentFile: Self.environmentFile, values: values))
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }

    /// Count the running analyses. The question needs only the database, so it also tells
    /// whether that still works.
    func check() async {
        struct Active: Decodable { var count: Int }
        guard let engine else { return }
        do {
            let active: Active = try await engine.call("analyses.active_count")
            running = active.count
            if outage != nil {
                outage = nil
                reload()
            }
        } catch let error as EngineError where error.isUnavailable {
            outage = error.detail
        } catch {}
    }

    func watch() async {
        while !Task.isCancelled {
            await check()
            try? await Task.sleep(for: .seconds(4))
        }
    }

    /// The screens with a search field.
    var hasSearch: Bool { path.isEmpty && [.overview, .markets, .history].contains(destination) }

    func reload() { reloads += 1 }
    func focusSearch() { searches += 1 }

    func open(_ route: Route, in destination: Destination? = nil) {
        if let destination { self.destination = destination }
        path.append(route)
    }

    /// Start an analysis and open its report.
    func analyze(_ parameters: [String: Parameter?], in destination: Destination? = nil) async throws {
        guard let engine else { return }
        let queued: QueuedAnalysis = try await engine.call("analyses.create", parameters)
        open(.analysis(queued.request.id), in: destination)
        await check()
    }

    func analyze(market id: String) async throws {
        try await analyze(["polymarket_market_id": .text(id), "include_premium": false])
    }

    func showMarkets(searching text: String = "", view: MarketBrowser.View = .trending) {
        markets.show(view, searching: text)
        destination = .markets
        path = []
    }

    func openLog() { NSWorkspace.shared.open(Self.log) }
}

/// Markets the user saved, kept in the settings of the app.
@Observable @MainActor
final class Bookmarks {
    private static let key = "savedMarkets"
    private(set) var all: [Bookmark]

    init() {
        let saved = UserDefaults.standard.data(forKey: Self.key)
        all = saved.flatMap { try? JSONDecoder().decode([Bookmark].self, from: $0) } ?? []
    }

    func contains(_ id: String) -> Bool { all.contains { $0.id == id } }

    func toggle(_ market: Bookmark) {
        if contains(market.id) { all.removeAll { $0.id == market.id } } else { all.insert(market, at: 0) }
        UserDefaults.standard.set(try? JSONEncoder().encode(all), forKey: Self.key)
    }
}
