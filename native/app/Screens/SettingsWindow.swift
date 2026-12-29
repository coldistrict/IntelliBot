import SwiftUI

struct SettingsWindow: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        TabView {
            Tab("API Keys", systemImage: "key") { KeysPane() }
            Tab("Providers", systemImage: "powerplug") { pane { ProvidersPane(engine: $0) } }
            Tab("Billing", systemImage: "creditcard") { pane { BillingPane(engine: $0) } }
        }
        .frame(width: 560, height: 480)
    }

    @ViewBuilder private func pane(@ViewBuilder _ content: (Engine) -> some View) -> some View {
        if let engine = app.engine, app.outage == nil {
            content(engine)
        } else {
            ContentUnavailableView("IntelliBot Is Not Running", systemImage: "externaldrive.badge.xmark",
                description: Text("Start the database first. API keys can be changed at any time."))
        }
    }
}

private struct KeysPane: View {
    @Environment(AppModel.self) private var app
    @State private var saved: [String: String] = [:]
    @State private var typed: [String: String] = [:]
    @State private var problem: String?
    @State private var note: String?
    @State private var hasChanged = false

    var body: some View {
        Form {
            Section {
                ForEach(Keys.names, id: \.name) { key in
                    SecureField(key.title, text: Binding { typed[key.name] ?? "" } set: { typed[key.name] = $0 }, prompt: Text("Not in Keychain"))
                }
            } footer: {
                Text("Keys are kept in your Mac’s Keychain. An empty field uses the key from the settings file.")
                    .foregroundStyle(.secondary)
            }
            if let problem { Notice(text: problem) }
            if let note { Text(note).foregroundStyle(.secondary) }
            HStack {
                if Keys.oldFile != nil {
                    Button("Copy Keys From the Old App", action: copy)
                        .help("Saves the old app’s keys that are not in the Keychain yet")
                }
                Spacer()
                Button("Revert") { typed = saved }.disabled(typed == saved)
                Button("Save", action: save).keyboardShortcut(.defaultAction).disabled(typed == saved)
            }
            if hasChanged {
                HStack {
                    Text("Changes apply the next time IntelliBot opens.")
                    Spacer()
                    Button("Quit and Reopen") {
                        app.reopens = true
                        NSApp.terminate(nil)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .onAppear { read() }
    }

    private func read() {
        saved = Dictionary(uniqueKeysWithValues: Keys.names.map { ($0.name, Keys.read($0.name) ?? "") })
        typed = saved
    }

    private func copy() {
        let result = Keys.copyFromOldApp()
        (problem, note) = (result.problem, result.problem == nil ? Keys.summary(result.copied) : nil)
        if !result.copied.isEmpty { hasChanged = true }
        // Keep what was typed but not saved yet.
        let edits = typed.filter { $0.value != saved[$0.key] }
        read()
        typed.merge(edits) { _, edit in edit }
    }

    private func save() {
        (problem, note) = (nil, nil)
        for key in Keys.names {
            let value = (typed[key.name] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            guard value != saved[key.name] else { continue }
            if let reason = Keys.save(key.name, value) {
                problem = "The \(key.title) key was not saved. \(reason)"
            } else {
                hasChanged = true
            }
        }
        if problem == nil { read() }
    }
}

private struct ProvidersPane: View {
    let engine: Engine
    @State private var status = Loader<ProviderStatus>()
    @State private var checks = Loader<[ProviderCheck]>()

    var body: some View {
        Form {
            if let status = status.value {
                Section {
                    ForEach(status.rows) { row in
                        let check = checks.value?.first { $0.provider == row.provider }
                        LabeledContent {
                            Badge(check?.title ?? (row.isConfigured ? "Configured" : row.provider == nil ? "Off" : "Not configured"), check?.tone ?? .plain)
                        } label: {
                            Text(row.name)
                            Text(check?.model ?? row.purpose)
                        }
                    }
                } footer: {
                    Text("A check asks OpenAI, Grok and Tavily for account details only. It costs nothing. Usage limits and billing can still stop an analysis.")
                        .foregroundStyle(.secondary)
                }
                if let problem = checks.problem ?? self.status.problem { Notice(text: problem) }
                HStack {
                    Spacer()
                    if checks.isLoading { ProgressView().controlSize(.small) }
                    Button("Check Keys") {
                        checks.clear()
                        Task {
                            await load()
                            await checks.load { try await engine.call("providers.check") }
                        }
                    }
                    .disabled(checks.isLoading)
                }
            } else {
                LoadState(problem: status.problem, title: "Provider status unavailable", retry: load)
            }
        }
        .formStyle(.grouped)
        .task { await load() }
    }

    private func load() async { await status.load { try await engine.call("providers.status") } }
}

private struct BillingPane: View {
    let engine: Engine
    @State private var billing = Loader<Billing>()

    var body: some View {
        Form {
            if let billing = billing.value {
                if let problem = self.billing.problem { Notice(text: problem) }
                item(billing.openai)
                item(billing.grok)
                HStack {
                    Text("Updated \(Format.moment(billing.refreshedAt))").foregroundStyle(.secondary)
                    Spacer()
                    Button("Refresh") { Task { await load(refresh: true) } }.disabled(self.billing.isLoading)
                }
            } else {
                LoadState(problem: billing.problem, title: "Billing unavailable") { await load() }
            }
        }
        .formStyle(.grouped)
        .refreshing(0, every: 300) { await load() }
    }

    private func item(_ item: Billing.Item) -> some View {
        Section(item.name) {
            LabeledContent(item.headline.label) {
                HStack {
                    Text(item.headline.value).font(.title3.weight(.semibold)).foregroundStyle(.primary).monospacedDigit()
                    Badge(item.badge.text, item.badge.tone)
                }
            }
            if item.provider == "openai", item.isAvailable {
                LabeledContent("Spent this month", value: Format.money(item.spentMonthUsd))
                LabeledContent("Monthly budget", value: Format.money(item.budgetUsd))
            }
            Text(item.message).font(.callout).foregroundStyle(.secondary)
            if !item.setupFields.isEmpty {
                LabeledContent("Add to the settings file") {
                    Text(item.setupFields.joined(separator: "\n")).font(.callout.monospaced()).textSelection(.enabled)
                }
            }
            WebLink("Open Provider Billing", item.dashboardUrl)
        }
    }

    private func load(refresh: Bool = false) async {
        await billing.load { try await engine.call("providers.billing", ["refresh": refresh ? true : nil]) }
    }
}
