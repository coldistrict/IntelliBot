import Cocoa
import Security
import WebKit

let info = Bundle.main.infoDictionary ?? [:]
let project = URL(fileURLWithPath: info["ProjectFolder"] as? String ?? "")
let port = ProcessInfo.processInfo.environment["INTELLIBOT_PORT"] ?? "3000"
let home = URL(string: "http://localhost:\(port)/")!

/// API keys kept in the login Keychain. A key saved here is used instead of the one in `.env`.
enum Keys {
    static let service = ProcessInfo.processInfo.environment["INTELLIBOT_KEYCHAIN"] ?? "IntelliBot"
    static let names = [
        ("OPENAI_API_KEY", "OpenAI"), ("XAI_API_KEY", "xAI (Grok)"),
        ("TAVILY_API_KEY", "Tavily search"), ("FRED_API_KEY", "FRED"),
    ]

    private static func item(_ name: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service, kSecAttrAccount as String: name]
    }

    static func read(_ name: String) -> String? {
        var query = item(name)
        query[kSecReturnData as String] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data
        else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// An empty value removes the saved key.
    static func save(_ name: String, _ value: String) -> OSStatus {
        let removed = SecItemDelete(item(name) as CFDictionary)
        if value.isEmpty { return removed == errSecItemNotFound ? errSecSuccess : removed }
        var new = item(name)
        new[kSecValueData as String] = Data(value.utf8)
        return SecItemAdd(new as CFDictionary, nil)
    }
}

/// The Python process. It stops when `window` closes, so it cannot outlive this app.
final class Server {
    private let process = Process()
    private let window = Pipe()
    static let log = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Logs/IntelliBot.log")

    init(onExit: @escaping () -> Void) throws {
        let backend = project.appendingPathComponent("backend")
        process.executableURL = backend.appendingPathComponent(".venv/bin/python")
        process.arguments = ["-m", "app.desktop", port]
        process.currentDirectoryURL = backend
        var environment = ProcessInfo.processInfo.environment
        for (name, _) in Keys.names { if let key = Keys.read(name) { environment[name] = key } }
        process.environment = environment
        FileManager.default.createFile(atPath: Self.log.path, contents: nil, attributes: [.posixPermissions: 0o600])
        let output = try FileHandle(forWritingTo: Self.log)
        process.standardOutput = output
        process.standardError = output
        process.standardInput = window
        process.terminationHandler = { _ in DispatchQueue.main.async(execute: onExit) }
        try process.run()
    }

    func stop() {
        process.terminationHandler = nil
        try? window.fileHandleForWriting.close()
        let deadline = Date().addingTimeInterval(5)
        while process.isRunning && Date() < deadline { usleep(50_000) }
        if process.isRunning { kill(process.processIdentifier, SIGKILL) }
    }
}

final class App: NSObject, NSApplicationDelegate, WKNavigationDelegate, WKUIDelegate {
    private let web = WKWebView(frame: .zero)
    private var window: NSWindow!
    private var server: Server?

    func applicationDidFinishLaunching(_: Notification) {
        NSApp.mainMenu = menu()
        web.navigationDelegate = self
        web.uiDelegate = self
        web.allowsBackForwardNavigationGestures = true
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1240, height: 860),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        window.title = "IntelliBot"
        window.appearance = NSAppearance(named: .aqua) // The pages are always light.
        window.contentMinSize = NSSize(width: 420, height: 500)
        window.contentView = web
        window.center()
        window.setFrameAutosaveName("main")
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        start()
    }

    // MARK: Starting and stopping

    private func start() {
        show("Starting…")
        ask("api/health") { reply in
            // Someone ran `make start`. Use that server, and leave it running on quit.
            if reply?["service"] as? String == "backend" { self.web.load(URLRequest(url: home)); return }
            do {
                self.server = try Server { self.failed("IntelliBot stopped unexpectedly.") }
                self.wait(until: Date().addingTimeInterval(60))
            } catch { self.failed("IntelliBot could not start. \(error.localizedDescription)") }
        }
    }

    private func wait(until deadline: Date) {
        ask("api/health") { reply in
            guard self.server != nil else { return }
            if reply != nil { self.openPages(); return }
            if Date() > deadline { self.failed("IntelliBot did not start within a minute."); return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { self.wait(until: deadline) }
        }
    }

    private func openPages() {
        // The server starts without its database, but then every page shows an error.
        ask("api/analyses?limit=1") { reply in
            guard self.server != nil else { return }
            if reply?["items"] == nil { self.failed("The database is not running."); return }
            self.web.load(URLRequest(url: home))
        }
    }

    private func failed(_ reason: String) {
        server?.stop()
        server = nil
        show(reason)
        let alert = NSAlert()
        alert.messageText = reason
        alert.informativeText = "Details are in the log."
        for title in ["Try Again", "Show Log", "Quit"] { alert.addButton(withTitle: title) }
        alert.beginSheetModal(for: window) { answer in
            switch answer {
            case .alertFirstButtonReturn: self.start()
            case .alertSecondButtonReturn: NSWorkspace.shared.open(Server.log); self.failed(reason)
            default: NSApp.terminate(nil)
            }
        }
    }

    private func ask(_ path: String, then: @escaping ([String: Any]?) -> Void) {
        let request = URLRequest(url: URL(string: path, relativeTo: home)!,
                                 cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        URLSession.shared.dataTask(with: request) { data, _, _ in
            let reply = data.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]
            DispatchQueue.main.async { then(reply) }
        }.resume()
    }

    private func show(_ message: String) {
        web.loadHTMLString("""
            <body style="font:15px -apple-system;color:#64748b;background:#f8fafc;display:grid;\
            place-items:center;height:95vh">\(message)</body>
            """, baseURL: nil)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }

    func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply {
        guard server != nil else { return .terminateNow }
        // Stopping during an analysis loses it. The next start runs it again and pays again.
        ask("api/analyses?limit=100") { reply in
            var quit = true
            let states = (reply?["items"] as? [[String: Any]] ?? []).compactMap { $0["status"] as? String }
            let count = states.filter { $0 == "queued" || $0 == "running" }.count
            if count > 0 {
                let alert = NSAlert()
                alert.messageText = count == 1 ? "An analysis is still running." : "\(count) analyses are still running."
                alert.informativeText = "If you quit now, it starts again from the beginning next time and can be charged again."
                alert.addButton(withTitle: "Keep Running")
                alert.addButton(withTitle: "Quit Anyway")
                quit = alert.runModal() == .alertSecondButtonReturn
            }
            if quit { self.server?.stop() }
            NSApp.reply(toApplicationShouldTerminate: quit)
        }
        return .terminateLater
    }

    func applicationShouldHandleReopen(_: NSApplication, hasVisibleWindows: Bool) -> Bool {
        window.makeKeyAndOrderFront(nil)
        return true
    }

    // MARK: Links

    func webView(_: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        guard let url = action.request.url, ["http", "https"].contains(url.scheme),
              url.host != home.host || url.port != home.port
        else { decisionHandler(.allow); return }
        // Only a click opens the browser. A page cannot do it by itself.
        if action.navigationType == .linkActivated { NSWorkspace.shared.open(url) }
        decisionHandler(.cancel)
    }

    func webView(_: WKWebView, createWebViewWith _: WKWebViewConfiguration, for action: WKNavigationAction,
                 windowFeatures _: WKWindowFeatures) -> WKWebView? {
        if let url = action.request.url, ["http", "https"].contains(url.scheme) { NSWorkspace.shared.open(url) }
        return nil
    }

    // MARK: Menu

    @objc private func reload() { web.reload() }
    @objc private func back() { web.goBack() }
    @objc private func forward() { web.goForward() }
    @objc private func showLog() { NSWorkspace.shared.open(Server.log) }

    @objc private func editKeys() {
        let fields = Keys.names.map { name, _ -> NSSecureTextField in
            let field = NSSecureTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
            field.stringValue = Keys.read(name) ?? ""
            field.placeholderString = "Not in Keychain"
            return field
        }
        let grid = NSGridView(views: zip(Keys.names, fields).map { [NSTextField(labelWithString: $0.1), $1] })
        grid.column(at: 1).width = 260
        grid.frame = NSRect(origin: .zero, size: grid.fittingSize)
        let alert = NSAlert()
        alert.messageText = "API Keys"
        alert.informativeText = "Saved in your Mac's Keychain. An empty field uses the key in the .env file. Changes apply the next time you open IntelliBot."
        alert.accessoryView = grid
        alert.window.initialFirstResponder = fields.first
        alert.addButton(withTitle: "Save")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        for ((name, title), field) in zip(Keys.names, fields) {
            let value = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            guard value != Keys.read(name) ?? "" else { continue }
            let status = Keys.save(name, value)
            if status != errSecSuccess {
                let problem = NSAlert()
                problem.messageText = "The \(title) key was not saved."
                problem.informativeText = SecCopyErrorMessageString(status, nil) as String? ?? "Error \(status)"
                problem.runModal()
            }
        }
    }

    private func menu() -> NSMenu {
        let bar = NSMenu()
        func add(_ title: String, _ items: [(String, Selector, String)?]) {
            let menu = NSMenu(title: title)
            for item in items {
                guard let (name, action, key) = item else { menu.addItem(.separator()); continue }
                let entry = menu.addItem(withTitle: name, action: action, keyEquivalent: key)
                if responds(to: action) { entry.target = self }
            }
            bar.addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = menu
        }
        add("IntelliBot", [
            ("API Keys…", #selector(editKeys), ","), ("Show Log", #selector(showLog), ""), nil,
            ("Hide IntelliBot", #selector(NSApplication.hide(_:)), "h"),
            ("Quit IntelliBot", #selector(NSApplication.terminate(_:)), "q"),
        ])
        add("Edit", [
            ("Undo", Selector(("undo:")), "z"), ("Redo", Selector(("redo:")), "Z"), nil,
            ("Cut", #selector(NSText.cut(_:)), "x"), ("Copy", #selector(NSText.copy(_:)), "c"),
            ("Paste", #selector(NSText.paste(_:)), "v"), ("Select All", #selector(NSText.selectAll(_:)), "a"),
        ])
        add("View", [
            ("Back", #selector(back), "["), ("Forward", #selector(forward), "]"), ("Reload", #selector(reload), "r"),
        ])
        add("Window", [
            ("Minimize", #selector(NSWindow.performMiniaturize(_:)), "m"),
            ("Close", #selector(NSWindow.performClose(_:)), "w"),
        ])
        return bar
    }
}

let delegate = App()
NSApplication.shared.delegate = delegate
NSApplication.shared.setActivationPolicy(.regular)
NSApplication.shared.run()
