import SwiftUI

/// One analysis: what it says, what it rests on, how it was calculated and what it did.
struct ReportScreen: View {
    enum Part: String, CaseIterable, Identifiable {
        case brief = "Brief", evidence = "Evidence", calculation = "Calculation", activity = "Activity"
        var id: Self { self }
    }

    let id: Int
    let engine: Engine
    @Environment(AppModel.self) private var app
    @State private var report = Loader<Report>()
    @State private var pollProblem: String?
    @State private var part = Part.brief
    @State private var factor: Int?
    @State private var attempt = 0
    @State private var asksToRerun = false
    @State private var isRerunning = false
    @State private var rerunProblem: String?
    @State private var journal = JournalDraft()
    @State private var hasRoom = true
    @State private var opensJournal = false
    @AppStorage("showsJournal") private var showsJournal = true

    var body: some View {
        Group {
            if let report = report.value {
                if report.isFailed && report.latestRun == nil { stopped(report) } else {
                    // An inspector next to the sidebar makes AppKit fail in a narrow window.
                    HStack(spacing: 0) {
                        parts(report)
                        if hasRoom, showsJournal, hasJournal {
                            Divider()
                            journal(report).frame(width: 280)
                        }
                    }
                    .noticesRoom($hasRoom, from: 760)
                }
            } else {
                LoadState(problem: report.problem, title: "Analysis unavailable", retry: load)
            }
        }
        .navigationTitle(report.value?.presentation.headline ?? "Analysis")
        .toolbar { toolbar }
        .refreshing(attempt, follow)
        .confirmationDialog("Run this analysis again?", isPresented: $asksToRerun) {
            Button("Run Again") { Task { await rerun() } }
        } message: {
            Text("The new run uses your providers and may be charged. It replaces the results shown here.")
        }
        .alert("The analysis could not start", isPresented: Binding { rerunProblem != nil } set: { _ in rerunProblem = nil }) {
        } message: {
            Text(rerunProblem ?? "")
        }
    }

    private func parts(_ report: Report) -> some View {
        VStack(spacing: 0) {
            if let problem = self.report.problem ?? pollProblem {
                Notice(text: "The analysis could not be refreshed. \(problem)", retry: load).padding(12)
            }
            switch part {
            case .brief: BriefView(report: report, inspect: inspect, rerun: { asksToRerun = true })
            case .evidence: EvidenceView(report: report)
            case .calculation: CalculationView(report: report, focus: factor)
            case .activity: ActivityView(report: report, engine: engine)
            }
        }
    }

    private func journal(_ report: Report) -> some View {
        JournalView(report: report, engine: engine, draft: $journal, refresh: load).id(report.latestRun?.id)
    }

    private var hasJournal: Bool { report.value.map { $0.latestRun != nil && !$0.isFailed } ?? false }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if let report = report.value, report.latestRun != nil || report.isRunning {
            ToolbarItem(placement: .principal) {
                Picker("Part of the report", selection: $part) {
                    ForEach(Part.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
            }
        }
        ToolbarItemGroup {
            Button("Run Again", systemImage: "arrow.clockwise") { asksToRerun = true }
                .help("Run this analysis again")
                .disabled(isRerunning || report.value?.isRunning != false)
            Button("Journal", systemImage: "sidebar.trailing") { if hasRoom { showsJournal.toggle() } else { opensJournal.toggle() } }
                .help(hasRoom && showsJournal ? "Hide the decision journal" : "Show the decision journal")
                .disabled(!hasJournal)
                .popover(isPresented: $opensJournal) {
                    if let report = report.value { journal(report).frame(width: 320, height: 520) }
                }
        }
    }

    private func stopped(_ report: Report) -> some View {
        ContentUnavailableView {
            Label(report.presentation.thesis, systemImage: "exclamationmark.octagon")
        } description: {
            Text(report.presentation.headline)
            Text(report.request.errorMessage ?? "The run stopped before completion.").textSelection(.enabled)
        } actions: {
            Button("Run Again") { asksToRerun = true }.buttonStyle(.borderedProminent).disabled(isRerunning)
            Button("Start a Different Analysis") { app.destination = .newAnalysis }
        }
    }

    private func inspect(_ factor: Int) { (self.factor, part) = (factor, .calculation) }

    // MARK: Loading

    private func load() async {
        await report.load { try await engine.call("analyses.get", ["id": .int(id)]) }
        pollProblem = nil
    }

    /// Load the report. While it runs, ask for its progress, and for the rest when a stage ends.
    private func follow() async {
        await load()
        while !Task.isCancelled, report.value?.isRunning == true {
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled, let shown = report.value else { continue }
            do {
                let new: ReportProgress = try await engine.call("analyses.progress", ["id": .int(id)])
                if shown.isMissingResults(of: new) { await load() } else { report.change { $0.apply(new) } }
                pollProblem = nil
            } catch {
                pollProblem = error.localizedDescription
            }
        }
    }

    private func rerun() async {
        isRerunning = true
        do {
            let _: QueuedAnalysis = try await engine.call("analyses.rerun", ["id": .int(id)])
            report.clear()
            journal = JournalDraft()
            (part, factor) = (.brief, nil)
            attempt += 1
            await app.check()
        } catch {
            rerunProblem = error.localizedDescription
        }
        isRerunning = false
    }
}
