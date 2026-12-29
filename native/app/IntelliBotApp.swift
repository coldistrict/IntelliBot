import SwiftUI

@main
enum Launcher {
    @MainActor static func main() {
        guard CommandLine.arguments.contains("--copy-keys") else { return IntelliBotApp.main() }
        let result = Keys.copyFromOldApp()
        if !result.copied.isEmpty || result.problem == nil { print(Keys.summary(result.copied)) }
        if let problem = result.problem { print(problem) }
        exit(result.problem == nil ? 0 : 1)
    }
}

struct IntelliBotApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        let app = delegate.app
        Window("IntelliBot", id: "main") {
            MainWindow().environment(app).opensOnlyWebPages()
        }
        .defaultSize(width: 1240, height: 860)
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("New Analysis") { app.destination = .newAnalysis; app.path = [] }.keyboardShortcut("n")
            }
            CommandGroup(after: .textEditing) {
                Button("Find…") { app.focusSearch() }
                    .keyboardShortcut("f")
                    .disabled(!app.hasSearch)
            }
            SidebarCommands()
            CommandGroup(before: .sidebar) {
                Button("Reload") { app.reload() }.keyboardShortcut("r")
            }
            CommandMenu("Go") {
                ForEach(Array(Destination.allCases.dropLast().enumerated()), id: \.element) { index, destination in
                    Button(destination.rawValue) { app.destination = destination; app.path = [] }
                        .keyboardShortcut(KeyEquivalent(Character("\(index + 1)")))
                }
                Divider()
                Button("Back") { _ = app.path.popLast() }
                    .keyboardShortcut("[")
                    .disabled(app.path.isEmpty)
            }
            CommandGroup(replacing: .help) {
                Button("Show Log") { app.openLog() }
            }
        }

        Settings {
            SettingsWindow().environment(app).opensOnlyWebPages()
        }
    }
}

extension View {
    /// Links open in the default browser, and only when they are web pages.
    fileprivate func opensOnlyWebPages() -> some View {
        environment(\.openURL, OpenURLAction { webAddress($0.absoluteString) == nil ? .discarded : .systemAction })
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let app = AppModel()

    override init() {
        super.init()
        // The Rust core writes its messages to standard error. Keep them for "Show Log".
        let log = AppModel.log.path
        FileManager.default.createFile(atPath: log, contents: nil, attributes: [.posixPermissions: 0o600])
        freopen(log, "a", stderr)
    }

    func applicationDidFinishLaunching(_: Notification) {
        Task {
            await Self.waitForEarlierApp()
            await app.start()
            await app.watch()
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }

    func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply {
        guard app.engine != nil else { return .terminateNow }
        Task {
            await app.check()
            let quits = Self.mayQuit(running: app.running)
            if quits, app.reopens { await Self.openAgain() }
            app.reopens = false
            NSApp.reply(toApplicationShouldTerminate: quits)
        }
        return .terminateLater
    }

    /// Stopping during an analysis loses it. The next start runs it again and pays again.
    private static func mayQuit(running count: Int) -> Bool {
        if count == 0 { return true }
        let alert = NSAlert()
        alert.messageText = count == 1 ? "An analysis is still running." : "\(count) analyses are still running."
        alert.informativeText =
            "If you quit now, it starts again from the beginning next time and can be charged again."
        alert.addButton(withTitle: "Keep Running")
        alert.addButton(withTitle: "Quit Anyway")
        return alert.runModal() == .alertSecondButtonReturn
    }

    // MARK: Opening again

    private static let waitOption = "-waitForProcess"

    /// Start a second copy, which waits for this one to end and release the database.
    private static func openAgain() async {
        let options = NSWorkspace.OpenConfiguration()
        options.createsNewApplicationInstance = true
        options.arguments = [waitOption, "\(ProcessInfo.processInfo.processIdentifier)"]
        options.environment = ProcessInfo.processInfo.environment
        _ = try? await NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: options)
    }

    private static func waitForEarlierApp() async {
        let earlier = pid_t(UserDefaults.standard.integer(forKey: String(waitOption.dropFirst())))
        guard earlier > 0 else { return }
        for _ in 0..<100 where kill(earlier, 0) == 0 { try? await Task.sleep(for: .milliseconds(100)) }
    }
}

struct MainWindow: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        Group {
            switch app.phase {
            case .starting: ProgressView("Starting…")
            case .failed(let reason): DatabaseProblem(reason: reason) { await app.start() }
            case .ready(let engine):
                ZStack {
                    // Keep the screens, so that nothing typed is lost during an outage.
                    ReadyWindow(engine: engine).disabled(app.outage != nil).opacity(app.outage == nil ? 1 : 0)
                    if let reason = app.outage { DatabaseProblem(reason: reason) { await app.check() } }
                }
            }
        }
        .frame(minWidth: 860, minHeight: 540)
    }
}

private struct DatabaseProblem: View {
    let reason: String
    let retry: () async -> Void
    @Environment(AppModel.self) private var app
    @State private var isTrying = false

    var body: some View {
        ContentUnavailableView {
            Label(reason, systemImage: "externaldrive.badge.xmark")
        } description: {
            Text(reason.hasPrefix("No database is set")
                ? "Write DATABASE_URL in Library/Application Support/IntelliBot/settings.env, then try again."
                : "Your research is safe. Start PostgreSQL, then try again. Details are in the log.")
        } actions: {
            Button("Try Again") {
                isTrying = true
                Task { await retry(); isTrying = false }
            }
            .buttonStyle(.borderedProminent)
            .disabled(isTrying)
            Button("Show Log") { app.openLog() }
        }
    }
}

private struct ReadyWindow: View {
    let engine: Engine
    @Environment(AppModel.self) private var app

    var body: some View {
        @Bindable var app = app
        NavigationSplitView {
            List(selection: Binding { app.destination } set: { if let new = $0 { app.destination = new } }) {
                ForEach(Destination.allCases) { place in
                    Label(place.rawValue, systemImage: place.symbol)
                        .badge(place == .history ? app.running : 0)
                }
            }
            .navigationSplitViewColumnWidth(min: 170, ideal: 190, max: 260)
            .safeAreaInset(edge: .bottom) {
                Label("Research only · No orders placed", systemImage: "checkmark.shield")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(10)
            }
        } detail: {
            NavigationStack(path: $app.path) {
                root.navigationDestination(for: Route.self) { route in
                    switch route {
                    case .analysis(let id): ReportScreen(id: id, engine: engine).id(route)
                    case .market(let id): MarketScreen(id: id, engine: engine).id(route)
                    }
                }
            }
        }
    }

    @ViewBuilder private var root: some View {
        switch app.destination {
        case .overview: OverviewScreen(engine: engine)
        case .markets: MarketsScreen(engine: engine)
        case .history: HistoryScreen(engine: engine)
        case .scoreboard: ScoreboardScreen(engine: engine)
        case .newAnalysis: NewAnalysisScreen(engine: engine)
        }
    }
}
