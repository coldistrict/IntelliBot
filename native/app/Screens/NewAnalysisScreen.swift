import SwiftUI

struct NewAnalysisScreen: View {
    let engine: Engine
    @Environment(AppModel.self) private var app
    @State private var isChecking = false
    @State private var isStarting = false
    @State private var problem: String?
    @State private var matchProblem: String?
    @State private var width: CGFloat = 760
    @FocusState private var isTyping: Bool

    var body: some View {
        @Bindable var app = app
        let draft = app.draft
        VStack(spacing: 0) {
            Form {
                Section {
                    Picker("Start from", selection: $app.draft.kind) {
                        ForEach(AnalysisDraft.Kind.allCases) { Text($0.title).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    TextField("Question", text: $app.draft.text, prompt: Text(draft.kind.placeholder), axis: .vertical)
                        .labelsHidden()
                        .font(.title3)
                        .lineLimit(draft.kind == .claim ? 3...6 : 1...3)
                        .focused($isTyping)
                    HStack {
                        Text(draft.kind.help).foregroundStyle(.secondary)
                        Spacer()
                        if draft.kind == .claim {
                            Menu("Examples") {
                                ForEach(AnalysisDraft.examples, id: \.self) { example in Button(example) { app.draft.text = example } }
                            }
                            .fixedSize()
                            Text("\(draft.text.count)/500").foregroundStyle(.secondary).monospacedDigit()
                        }
                    }
                    .font(.callout)
                } header: {
                    Text("Research question")
                }
                if draft.kind == .claim { linking }
                Section("Options") {
                    Picker("Template", selection: $app.draft.template) {
                        Text("Detect automatically").tag(Template?.none)
                        Divider()
                        ForEach(Template.allCases) { Text($0.title).tag(Template?.some($0)) }
                    }
                    TextField("Deadline (optional)", text: $app.draft.deadline, prompt: Text("June 30, 2027"))
                    Toggle("Include live X intelligence", isOn: $app.draft.usesLiveX)
                    Toggle("Use premium sources", isOn: $app.draft.premium)
                }
            }
            .formStyle(.grouped)
            .contentMargins(.horizontal, max(0, (width - 760) / 2), for: .scrollContent)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            Divider()
            if let problem { Notice(text: problem).padding([.horizontal, .top], 12) }
            HStack {
                Text("A run uses your providers and may be charged.").foregroundStyle(.secondary)
                SettingsLink { Text("Check Settings…") }.buttonStyle(.link)
                Spacer()
                if isStarting { ProgressView().controlSize(.small) }
                Button("Run Analysis", action: start)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.return)
                    .help("Run the analysis (⌘↩)")
                    .disabled(!draft.isValid || isChecking || isStarting)
            }
            .padding(14)
        }
        .navigationTitle("New Analysis")
        .onAppear { isTyping = true }
        .onChange(of: draft.text) { (problem, matchProblem) = (nil, nil) }
    }

    private var linking: some View {
        @Bindable var app = app
        let draft = app.draft
        return Section("Polymarket") {
            Toggle(isOn: $app.draft.linksMarket) {
                Text("Link a matching market")
                Text("Compares the forecast with market odds, and tracks the outcome on the scoreboard, when a confident match exists.")
            }
            if draft.linksMarket {
                HStack {
                    Button("Preview Market Matches") { preview() }.disabled(!draft.isValid || isChecking || isStarting)
                    if isChecking { ProgressView().controlSize(.small) }
                }
                if let note = matchProblem ?? draft.matchNote { Text(note).font(.callout).foregroundStyle(.secondary) }
                if let candidates = draft.matches?.candidates, !candidates.isEmpty {
                    Picker("Market", selection: $app.draft.selected) {
                        ForEach(candidates) { candidate in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(candidate.title)
                                Text("\(Format.sentence(candidate.confidence)) confidence · \(Format.wholePercent(candidate.score)) match")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            .padding(.vertical, 3)
                            .tag(String?.some(candidate.id))
                        }
                        Text("None of these. Run without a market").padding(.vertical, 3).tag(String?.none)
                    }
                    .pickerStyle(.radioGroup)
                    .labelsHidden()
                }
            }
        }
    }

    private func preview() {
        let claim = app.draft.value
        app.draft.forgetMatches()
        matchProblem = nil
        isChecking = true
        Task {
            do {
                let found: MarketCandidates = try await engine.call("markets.link_candidates", ["custom_claim": .text(claim)])
                app.draft.show(found, for: claim)
            } catch {
                if claim == app.draft.value { matchProblem = error.localizedDescription }
            }
            isChecking = false
        }
    }

    private func start() {
        problem = nil
        isStarting = true
        Task {
            do {
                try await app.analyze(app.draft.parameters, in: .history)
                app.draft = AnalysisDraft()
            } catch {
                problem = error.localizedDescription
            }
            isStarting = false
        }
    }
}
