import SwiftUI

@main
struct IntelliBotApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        Window("IntelliBot", id: "main") {
            MainWindow().environment(delegate.app)
        }
        .defaultSize(width: 1240, height: 860)
        .commands {
            CommandGroup(after: .appSettings) {
                Button("Show Log") { NSWorkspace.shared.open(AppModel.log) }
            }
            CommandGroup(replacing: .newItem) {
                Button("New Analysis") { delegate.app.section = .newAnalysis }.keyboardShortcut("n")
            }
            CommandMenu("Go") {
                ForEach(Array(Section.allCases.enumerated()), id: \.element) { index, section in
                    Button(section.rawValue) { delegate.app.section = section; delegate.app.path = [] }
                        .keyboardShortcut(KeyEquivalent(Character("\(index + 1)")))
                }
                Divider()
                Button("Back") { _ = delegate.app.path.popLast() }
                    .keyboardShortcut("[")
                    .disabled(delegate.app.path.isEmpty)
            }
        }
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
        Task { await app.start() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }

    func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply {
        guard let engine = app.engine else { return .terminateNow }
        Task {
            struct Active: Decodable { var count: Int }
            let active: Active? = try? await engine.call("analyses.active_count")
            NSApp.reply(toApplicationShouldTerminate: Self.mayQuit(running: active?.count ?? 0))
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
}

struct MainWindow: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        switch app.phase {
        case .starting:
            ProgressView("Starting…").frame(minWidth: 760, minHeight: 500)
        case .failed(let reason):
            ContentUnavailableView {
                Label(reason, systemImage: "externaldrive.badge.xmark")
            } description: {
                Text("Your research is safe. Start PostgreSQL, then try again. Details are in the log.")
            } actions: {
                Button("Try Again") { Task { await app.start() } }.buttonStyle(.borderedProminent)
                Button("Show Log") { NSWorkspace.shared.open(AppModel.log) }
            }
            .frame(minWidth: 760, minHeight: 500)
        case .ready(let engine):
            ReadyWindow(engine: engine)
        }
    }
}

private struct ReadyWindow: View {
    let engine: Engine
    @Environment(AppModel.self) private var app

    var body: some View {
        @Bindable var app = app
        NavigationSplitView {
            List(selection: Binding { app.section } set: { if let new = $0 { app.section = new } }) {
                ForEach(Section.allCases) { Label($0.rawValue, systemImage: $0.symbol) }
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
                    case .analysis(let id): Text("Analysis \(id)")
                    case .market(let id): Text("Market \(id)")
                    }
                }
            }
        }
        .frame(minWidth: 860, minHeight: 540)
    }

    @ViewBuilder private var root: some View {
        switch app.section {
        case .history: HistoryScreen(engine: engine)
        default: ContentUnavailableView(app.section.rawValue, systemImage: app.section.symbol)
        }
    }
}
