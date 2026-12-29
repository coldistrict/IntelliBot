import SwiftUI

/// How accurate the forecasts were, once their markets resolved.
struct ScoreboardScreen: View {
    private enum Part: String, CaseIterable, Identifiable {
        case summary = "Summary", resolved = "Resolved", pending = "Pending"
        var id: Self { self }
    }

    let engine: Engine
    @Environment(AppModel.self) private var app
    @State private var board = Loader<Scoreboard>()
    @State private var part = Part.summary
    @State private var selection: Int?
    @State private var isWide = true
    @State private var isChecking = false
    @State private var note: String?

    var body: some View {
        VStack(spacing: 0) {
            if let note { Notice(text: note, tone: .plain).padding(12) }
            if let board = board.value {
                if let problem = self.board.problem { Notice(text: problem, retry: load).padding(12) }
                switch part {
                case .summary: summary(board)
                case .resolved: resolved(board.resolved)
                case .pending: pending(board.pending)
                }
            } else {
                LoadState(problem: board.problem, title: "The scoreboard cannot be loaded", retry: load)
            }
        }
        .noticesRoom($isWide, from: 800)
        .navigationTitle("Scoreboard")
        .toolbar {
            ToolbarItem(placement: .principal) {
                Picker("Part of the scoreboard", selection: $part) {
                    ForEach(Part.allCases) { Text(title($0)).tag($0) }
                }
                .pickerStyle(.segmented)
            }
            ToolbarItem {
                Button(isChecking ? "Checking…" : "Check for Resolutions", systemImage: "checkmark.arrow.trianglehead.counterclockwise", action: check)
                    .labelStyle(.titleAndIcon)
                    .help("Ask Polymarket which pending markets have an outcome")
                    .disabled(isChecking)
            }
        }
        .refreshing("scoreboard", load)
    }

    private func title(_ part: Part) -> String {
        guard let board = board.value else { return part.rawValue }
        return switch part {
        case .summary: part.rawValue
        case .resolved: "\(part.rawValue)  \(board.resolved.count)"
        case .pending: "\(part.rawValue)  \(board.pending.count)"
        }
    }

    private func load() async { await board.load { try await engine.call("calibration.scoreboard") } }

    private func check() {
        (isChecking, note) = (true, nil)
        Task {
            do {
                let result: OutcomeRefresh = try await engine.call("calibration.refresh")
                note = result.note
                await load()
            } catch {
                note = error.localizedDescription
            }
            isChecking = false
        }
    }

    // MARK: Summary

    private func summary(_ board: Scoreboard) -> some View {
        let summary = board.summary
        return Page(width: 1100) {
            Card {
                Columns(minimum: 200, spacing: 24) {
                    Figure("Resolved markets", big: "\(summary.resolvedMarkets)",
                        note: "\(Format.count(summary.resolvedRuns, "run")) on them, \(summary.pendingRuns) awaiting resolution, \(summary.unlinkedRuns) without a linked market")
                    Figure("Model or market", big: summary.verdict.title, note: summary.verdict.note)
                    Figure("Direction right", big: summary.hitRate, note: "Forecasts above or below 50% on the right side")
                    Figure("Simulated profit", big: Format.signedMoney(summary.totalPnl), tone: summary.profitTone,
                        note: "\(Format.count(summary.tradeCount, "trade")) at $100, \(summary.tradeWins) won, "
                            + (summary.roiPerTrade.map { "\(Format.percent($0)) per trade" } ?? "no result yet"))
                }
            }
            scores(summary)
            if summary.unlinkedRuns > 0 {
                HStack {
                    Text("\(Format.count(summary.unlinkedRuns, "run")) without a linked market can never be scored.").foregroundStyle(.secondary)
                    Button("Browse Markets") { app.showMarkets() }
                }
            }
            if summary.resolvedRuns == 0 {
                Card("No resolved markets yet") {
                    Text("Analyze live Polymarket markets, then come back after they resolve. Once a market closes with a final outcome, its run is scored here. Claims without a linked market cannot be scored.")
                        .foregroundStyle(.secondary)
                }
            } else {
                buckets(board.buckets)
                Columns(minimum: 380, spacing: 18) {
                    slices("By template", board.templateSlices)
                    slices("By confidence", board.confidenceSlices)
                }
            }
        }
    }

    private func scores(_ summary: Scoreboard.Summary) -> some View {
        Card("Brier scores") {
            Text("Lower is more accurate. Always forecasting 50% scores 0.25, the dashed line. Each market counts once, with its first forecast.")
                .font(.callout).foregroundStyle(.secondary)
            Grid(horizontalSpacing: 18, verticalSpacing: 12) {
                ForEach(summary.scores) { score in
                    GridRow {
                        Text(score.label).gridColumnAlignment(.leading)
                        bar(score).accessibilityHidden(true)
                        Text(Format.brier(score.brier)).fontWeight(.semibold).gridColumnAlignment(.trailing)
                        Text(Format.count(score.markets, "market")).foregroundStyle(.secondary).gridColumnAlignment(.trailing)
                    }
                    .monospacedDigit()
                    .accessibilityElement(children: .combine)
                }
            }
            Divider()
            Columns(minimum: 170, spacing: 14) {
                Figure("Your decisions right", summary.userAfterCalls == 0 ? "—" : "\(summary.userAfterHits) of \(summary.userAfterCalls)")
                Figure("Eligible forecasts", "\(summary.publishedForecasts)")
                Figure("Distinct markets", "\(summary.distinctMarkets)")
                Figure("Repeated forecasts", "\(summary.repeatedForecasts)")
                Figure("Excluded or unclassified", "\(summary.unknownForecasts)")
            }
        }
    }

    private func bar(_ score: Scoreboard.Summary.Score) -> some View {
        GeometryReader { space in
            ZStack(alignment: .leading) {
                Capsule().fill(.quaternary).frame(height: 7)
                if let brier = score.brier {
                    Capsule().fill(score.who == .model ? Color.accentColor : score.who == .market ? .secondary : .green)
                        .frame(width: max(3, min(brier, 1) * space.size.width), height: 7)
                }
                Path { path in
                    path.move(to: CGPoint(x: space.size.width / 4, y: 0))
                    path.addLine(to: CGPoint(x: space.size.width / 4, y: 16))
                }
                .stroke(.secondary, style: StrokeStyle(lineWidth: 1, dash: [2]))
            }
        }
        .frame(minWidth: 80)
        .frame(height: 16)
    }

    private func buckets(_ buckets: [Scoreboard.Bucket]) -> some View {
        Card("Forecasts and actual outcomes") {
            grid(["Forecast", "Markets", "Average forecast", "Resolved Yes"], buckets) {
                [$0.label, "\($0.count)", Format.nearPercent($0.avgPHat), Format.wholePercent($0.actualYesRate)]
            }
        }
    }

    private func slices(_ title: String, _ slices: [Scoreboard.Slice]) -> some View {
        Card(title) {
            if slices.isEmpty { Text("No resolved markets in this view yet.").foregroundStyle(.secondary) } else {
                grid(["", "Markets", "Brier", "Hit rate", "Profit"], slices) {
                    [Format.sentence($0.key), "\($0.markets)", Format.brier($0.avgModelBrier), Format.wholePercent($0.directionHitRate),
                        Format.signedMoney($0.totalPnl)]
                }
            }
        }
    }

    /// A small table: the first column holds names, the others numbers.
    private func grid<Row: Identifiable>(_ titles: [String], _ rows: [Row], cells: @escaping (Row) -> [String]) -> some View {
        Grid(horizontalSpacing: 16, verticalSpacing: 9) {
            GridRow { line(titles) }.font(.callout).foregroundStyle(.secondary)
            ForEach(rows) { row in
                Divider()
                GridRow { line(cells(row)) }.monospacedDigit().accessibilityElement(children: .combine)
            }
        }
    }

    private func line(_ cells: [String]) -> some View {
        ForEach(Array(cells.enumerated()), id: \.offset) { index, text in
            // Equal columns would cut off a long name beside short numbers.
            Text(text).fixedSize().frame(maxWidth: index == 0 ? .infinity : nil, alignment: .leading)
                .gridColumnAlignment(index == 0 ? .leading : .trailing)
        }
    }

    // MARK: Runs

    @ViewBuilder private func resolved(_ rows: [Scoreboard.Resolved]) -> some View {
        if rows.isEmpty {
            ContentUnavailableView("No Resolved Runs", systemImage: "flag.checkered", description: Text("Runs appear here after their market has an outcome."))
        } else {
            Table(rows, selection: $selection) {
                TableColumn("Question") { name($0.title, $0.note) }.width(min: 190)
                TableColumn("Model") { Text(Format.nearPercent($0.pHat)).monospacedDigit() }.width(50)
                TableColumn("Market") { Text(Format.nearPercent($0.marketMidProb)).foregroundStyle(.secondary).monospacedDigit() }.width(52)
                TableColumn("Outcome") { Badge($0.outcome.capitalized, $0.outcome == "yes" ? .good : .bad) }.width(62)
                TableColumn("Call") { row in
                    if let hit = row.directionHit { Badge(hit ? "Hit" : "Miss", hit ? .good : .bad) } else { Text("—").foregroundStyle(.secondary) }
                }
                .width(56)
                TableColumn("Brier") { Text(Format.brier($0.modelBrier)).monospacedDigit() }.width(52)
                if isWide { TableColumn("Trade") { Text($0.trade).foregroundStyle(.secondary) }.width(84) }
                TableColumn("Profit") { row in
                    Text(Format.signedMoney(row.tradePnl)).fontWeight(.semibold).monospacedDigit()
                        .foregroundStyle(Tone(row.tradePnl).textColor)
                }
                .width(74)
            }
            .contextMenu(forSelectionType: Int.self) { ids in
                Button("Open Report") { open(ids, rows.map { ($0.id, $0.analysisRequestId) }) }.disabled(ids.isEmpty)
            } primaryAction: { ids in
                open(ids, rows.map { ($0.id, $0.analysisRequestId) })
            }
        }
    }

    @ViewBuilder private func pending(_ rows: [Scoreboard.Pending]) -> some View {
        if rows.isEmpty {
            ContentUnavailableView("Nothing Pending", systemImage: "hourglass", description: Text("Forecasts wait here until their market resolves."))
        } else {
            Table(rows, selection: $selection) {
                TableColumn("Question") { name($0.title, $0.note) }.width(min: 240)
                TableColumn("Model") { Text(Format.nearPercent($0.pHat)).monospacedDigit() }.width(54)
                TableColumn("Closes") { Text($0.marketExpiryAt.map(Format.day) ?? "—").foregroundStyle(.secondary) }.width(96)
                TableColumn("State") { row in
                    if row.expiredUnresolved { Badge("Expired, unresolved", .caution) } else { Badge("Waiting") }
                }
                .width(140)
            }
            .contextMenu(forSelectionType: Int.self) { ids in
                Button("Open Report") { open(ids, rows.map { ($0.id, $0.analysisRequestId) }) }.disabled(ids.isEmpty)
            } primaryAction: { ids in
                open(ids, rows.map { ($0.id, $0.analysisRequestId) })
            }
        }
    }

    private func name(_ title: String, _ note: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).fontWeight(.medium).lineLimit(2)
            Text(note).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.vertical, 4)
        .help(title)
    }

    private func open(_ ids: Set<Int>, _ rows: [(run: Int, request: Int)]) {
        if let row = rows.first(where: { ids.contains($0.run) }) { app.open(.analysis(row.request)) }
    }
}
