import SwiftUI

struct HistoryScreen: View {
    private enum Filter: String, CaseIterable, Identifiable {
        case all, active, complete, failed
        var id: Self { self }

        func count(_ counts: [String: Int]) -> Int {
            switch self {
            case .all: counts.values.reduce(0, +)
            case .active: counts["queued", default: 0] + counts["running", default: 0]
            case .complete, .failed: counts[rawValue, default: 0]
            }
        }
    }

    private struct Query: Hashable {
        var text = ""
        var filter = Filter.all
        var template: Template?
        var offset = 0
    }

    let engine: Engine
    @Environment(AppModel.self) private var app
    @State private var query = Query()
    @State private var typed = ""
    @State private var selection: AnalysisSummary.ID?
    @State private var list = Loader<AnalysisList>()
    @State private var isWide = true
    private let pageSize = 20

    var body: some View {
        VStack(spacing: 0) {
            filters
            Divider()
            if let page = list.value {
                if let problem = list.problem {
                    Label(problem, systemImage: "exclamationmark.triangle").foregroundStyle(Tone.bad.textColor).padding(8)
                }
                if page.items.isEmpty { empty } else { table(page.items) }
                if page.total > pageSize || query.offset > 0 {
                    Divider()
                    pages(page)
                }
            } else {
                LoadState(problem: list.problem, title: "The research log cannot be loaded", retry: load)
            }
        }
        .noticesRoom($isWide, from: 780)
        .navigationTitle("History")
        .searching($typed, prompt: "Search history")
        .task(id: typed) {
            let text = typed.trimmingCharacters(in: .whitespaces)
            guard text != query.text else { return }
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { change { $0.text = text } }
        }
        .refreshing(query, every: query.filter == .active ? 5 : 30, load)
    }

    private var filters: some View {
        HStack {
            Picker("Status", selection: Binding { query.filter } set: { new in change { $0.filter = new } }) {
                ForEach(Filter.allCases) { filter in
                    let count = list.value.map { "  \(filter.count($0.statusCounts))" } ?? ""
                    Text(filter.rawValue.capitalized + count).tag(filter)
                }
            }
            .pickerStyle(.segmented)
            .fixedSize()
            Spacer()
            Picker("Template", selection: Binding { query.template } set: { new in change { $0.template = new } }) {
                Text("All templates").tag(Template?.none)
                Divider()
                ForEach(Template.allCases) { Text($0.title).tag(Template?.some($0)) }
            }
            .fixedSize()
        }
        .labelsHidden()
        .padding(12)
    }

    private func table(_ items: [AnalysisSummary]) -> some View {
        Table(items, selection: $selection) {
            TableColumn("Market or claim") { item in
                HStack(spacing: 10) {
                    Image(systemName: (item.templateSelected ?? .general).symbol)
                        .foregroundStyle(.tint)
                        .frame(width: 22)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.title).fontWeight(.medium).lineLimit(2)
                        Text(item.note).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                .padding(.vertical, 4)
                .help(item.title)
            }
            .width(min: 230)
            TableColumn("Market Yes") { Text(Format.percent($0.marketPrior)).foregroundStyle(.secondary).monospacedDigit() }
                .width(76)
            TableColumn("Model Yes") { item in
                Text(item.isInvalid ? "—" : Format.percent(item.forecastYes)).fontWeight(.semibold).monospacedDigit()
            }
            .width(72)
            if isWide {
                TableColumn("Confidence") { item in
                    Text(item.isInvalid ? "—" : item.latestConfidenceLabel?.capitalized ?? "—").foregroundStyle(.secondary)
                }
                .width(76)
            }
            TableColumn("Status") { Badge($0.statusText, $0.statusTone) }
                .width(94)
            TableColumn("Updated") { item in
                Text(Format.day(item.updatedAt)).foregroundStyle(.secondary)
                    .help(item.updatedAt.formatted(date: .long, time: .standard))
            }
            .width(96)
        }
        .contextMenu(forSelectionType: AnalysisSummary.ID.self) { ids in
            if let id = ids.first { Button("Open Report") { app.open(.analysis(id)) } }
        } primaryAction: { ids in
            if let id = ids.first { app.open(.analysis(id)) }
        }
    }

    private var empty: some View {
        ContentUnavailableView {
            Label(isFiltered ? "No analyses match your filters" : "No analyses yet", systemImage: "tray")
        } actions: {
            if isFiltered {
                Button("Clear Filters") { typed = ""; query = Query() }
            } else {
                Button("New Analysis") { app.destination = .newAnalysis }
            }
        }
    }

    private func pages(_ page: AnalysisList) -> some View {
        HStack {
            Text(page.items.isEmpty ? "End of history"
                : "\(query.offset + 1)–\(query.offset + page.items.count) of \(page.total)")
                .foregroundStyle(.secondary)
                .monospacedDigit()
            Spacer()
            Button("Previous", systemImage: "chevron.left") { query.offset -= pageSize }
                .disabled(query.offset == 0)
            Button("Next", systemImage: "chevron.right") { query.offset += pageSize }
                .disabled(query.offset + pageSize >= page.total)
        }
        .padding(10)
    }

    private var isFiltered: Bool { !query.text.isEmpty || query.filter != .all || query.template != nil }

    /// A new question starts on its first page.
    private func change(_ edit: (inout Query) -> Void) {
        edit(&query)
        query.offset = 0
    }

    private func load() async {
        let query = query
        await list.load {
            try await engine.call("analyses.list", [
                "limit": .int(pageSize), "offset": .int(query.offset),
                "q": query.text.isEmpty ? nil : .text(query.text),
                "state": query.filter == .all ? nil : .text(query.filter.rawValue),
                "template": query.template.map { .text($0.rawValue) },
            ])
        }
    }
}
