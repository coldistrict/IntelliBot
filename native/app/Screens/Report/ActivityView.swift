import SwiftUI

/// The stages of a run and every call it made.
struct ActivityView: View {
    private enum Kind: String, CaseIterable { case stages = "Stages", calls = "Calls" }

    let report: Report
    let engine: Engine
    @State private var ledger = Loader<Ledger>()
    @State private var kind = Kind.stages
    @State private var stage: String?
    @State private var call: Int?
    @State private var order = [KeyPathComparator(\Ledger.Event.createdAt)]

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 16) {
                Picker("Show", selection: $kind) { ForEach(Kind.allCases, id: \.self) { Text($0.rawValue) } }
                    .pickerStyle(.segmented).labelsHidden().fixedSize()
                Spacer()
                if let totals = ledger.value?.totals {
                    Text([
                        Format.count(totals.calls, "call"), "\(totals.cacheHits) cached", Format.count(totals.tokens, "token"),
                        Format.money(totals.estimatedCostUsd, digits: 4),
                    ].joined(separator: " · "))
                    .font(.callout).foregroundStyle(.secondary).monospacedDigit().lineLimit(1)
                    .help("The cost is estimated from recorded model calls. Separate search charges may apply.")
                }
            }
            .padding(12)
            Divider()
            switch kind {
            case .stages: stages
            case .calls: calls
            }
        }
        // A running analysis keeps adding calls.
        .refreshing(report.isRunning, every: report.isRunning ? 5 : nil, load)
    }

    private func load() async {
        await ledger.load { try await engine.call("analyses.ledger", ["id": .int(report.request.id)]) }
    }

    private var stages: some View {
        Table(report.progress.stages, selection: $stage) {
            TableColumn("Stage") { stage in
                HStack(spacing: 8) {
                    StageIcon(status: stage.status)
                    Text(stage.label)
                }
                .help(stage.description)
            }
            .width(min: 170, ideal: 190, max: 240)
            TableColumn("Took") { stage in
                Text(stage.startedAt.flatMap { start in stage.completedAt.map { Format.duration($0.timeIntervalSince(start)) } } ?? "—")
                    .foregroundStyle(.secondary).monospacedDigit()
            }
            .width(64)
            TableColumn("Result") { stage in
                Text(stage.note ?? Format.sentence(stage.status)).lineLimit(3).foregroundStyle(.secondary).help(stage.note ?? "")
                    .padding(.vertical, 3)
            }
        }
    }

    @ViewBuilder private var calls: some View {
        if let events = ledger.value?.calls, !events.isEmpty {
            VStack(spacing: 0) {
                Table(events.sorted(using: order), selection: $call, sortOrder: $order) {
                    TableColumn("Time", value: \.createdAt) { Text($0.createdAt, format: .dateTime.hour().minute().second()).monospacedDigit() }
                        .width(88)
                    TableColumn("Task", value: \.task) { Text($0.task) }.width(min: 110, ideal: 150)
                    TableColumn("Service", value: \.service) { Text($0.service).foregroundStyle(.secondary) }.width(min: 110, ideal: 170)
                    TableColumn("Result", value: \.result) { Badge($0.result, $0.tone) }.width(min: 80, ideal: 130)
                    TableColumn("Tokens", value: \.tokens) { number("\($0.tokens)") }.width(60)
                    TableColumn("Time taken", value: \.latencyMs) { number("\(Format.decimal(Double($0.latencyMs) / 1000, 1))s") }.width(76)
                    TableColumn("Cost", value: \.estimatedCostUsd) { number(Format.money($0.estimatedCostUsd, digits: 4)) }.width(64)
                }
                if let event = events.first(where: { $0.id == call }) {
                    Divider()
                    details(event)
                }
            }
        } else if ledger.value != nil {
            ContentUnavailableView(
                "No Calls Recorded", systemImage: "list.bullet.rectangle",
                description: Text("Runs made before the execution ledger existed have no list of calls."))
        } else {
            LoadState(problem: ledger.problem, title: "The ledger cannot be loaded", retry: load)
        }
    }

    private func number(_ text: String) -> some View {
        Text(text).monospacedDigit().foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .trailing)
    }

    private func details(_ event: Ledger.Event) -> some View {
        ScrollView {
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 16, verticalSpacing: 5) {
                row("Stage", Format.sentence(event.stageKey))
                if let version = event.promptVersion { row("Prompt", version) }
                row("Attempts", "\(event.attemptCount)")
                if let error = event.errorClass { row("Error", error) }
                if case .object(let values) = event.detailJson {
                    ForEach(values.sorted { $0.key < $1.key }, id: \.key) { row(Format.sentence($0.key), $0.value.line) }
                }
            }
            .font(.callout)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
        }
        .frame(height: 150)
    }

    private func row(_ label: String, _ value: String) -> some View {
        GridRow {
            Text(label).foregroundStyle(.secondary)
            Text(value).textSelection(.enabled)
        }
    }
}
