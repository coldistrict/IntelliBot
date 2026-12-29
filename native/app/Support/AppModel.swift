import AppKit
import Observation

enum Section: String, CaseIterable, Identifiable {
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
    var section = Section.overview {
        didSet { if section != oldValue { path = [] } }
    }
    var path: [Route] = []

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

    func start() async {
        phase = .starting
        do {
            phase = .ready(try await Engine.open(environmentFile: Self.environmentFile, values: Keys.all()))
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }

    func open(_ route: Route, in section: Section? = nil) {
        if let section { self.section = section }
        path.append(route)
    }
}
