import SwiftUI

/// What the user thought before and after reading, and their review of the run.
struct JournalView: View {
    let report: Report
    let engine: Engine
    let refresh: () async -> Void
    @State private var journal = Loader<Journal>()
    @State private var isSaving = false
    @State private var problem: String?

    @State private var estimate = "50"
    @State private var intent = Decision.noBet
    @State private var decision = Decision.noBet
    @State private var conviction = 3
    @State private var rationale = ""
    @State private var changed = ""
    @State private var verdict = "approve"
    @State private var note = ""

    private var chance: Double? {
        Double(estimate.trimmingCharacters(in: .whitespaces).replacing(",", with: ".")).flatMap { (0...100).contains($0) ? $0 / 100 : nil }
    }
    private var id: Parameter { .int(report.request.id) }

    var body: some View {
        Form {
            if let problem = problem ?? journal.problem { Notice(text: problem) }
            Section {
                LabeledContent("Yes, in percent") {
                    TextField("Yes, in percent", text: $estimate).labelsHidden().multilineTextAlignment(.trailing).frame(width: 56)
                }
                decisions("Intent", $intent)
                Button("Save First Estimate") {
                    save("analyses.journal_before", [
                        "id": id, "prior_probability": chance.map { .number($0) }, "intended_action": .text(intent.rawValue),
                    ])
                }
                .disabled(chance == nil || isBusy)
            } header: {
                Text("Before reading")
            } footer: {
                Text("Record what you think before the report changes it.").foregroundStyle(.secondary)
            }
            if !report.isRunning {
                Section("After reading") {
                    decisions("Decision", $decision)
                    Picker("Conviction", selection: $conviction) { ForEach(1...5, id: \.self) { Text("\($0) of 5").tag($0) } }
                    text("Why this decision?", $rationale)
                    text("What changed after research?", $changed)
                    Button("Save Decision") {
                        save("analyses.journal_after", [
                            "id": id, "decision": .text(decision.rawValue), "conviction": .int(conviction),
                            "rationale": .text(rationale), "what_changed": .text(changed),
                        ]) { (rationale, changed) = ("", "") }
                    }
                    .disabled(rationale.allSatisfy(\.isWhitespace) || isBusy)
                }
            }
            entries
            review
        }
        .formStyle(.grouped)
        .task { await journal.load { try await engine.call("analyses.journal", ["id": id]) } }
    }

    @ViewBuilder private var entries: some View {
        if let events = journal.value?.events, !events.isEmpty {
            Section("Saved entries") {
                ForEach(events.reversed()) { event in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(event.line).fontWeight(.medium)
                        ForEach(["rationale", "what_changed"].compactMap { event.payloadJson[$0]?.text }, id: \.self) { Text($0) }
                        Text(Format.moment(event.createdAt)).font(.caption).foregroundStyle(.secondary)
                    }
                    .textSelection(.enabled)
                }
            }
        }
    }

    @ViewBuilder private var review: some View {
        if report.request.status == .complete {
            Section("Review of this run") {
                Picker("Verdict", selection: $verdict) {
                    ForEach(["approve", "reject", "watch", "rerun"], id: \.self) { Text($0.capitalized) }
                }
                text("Note (optional)", $note)
                Button("Save Review") {
                    let written = note.trimmingCharacters(in: .whitespacesAndNewlines)
                    save("analyses.review", ["id": id, "decision": .text(verdict), "note": written.isEmpty ? nil : .text(written)]) {
                        note = ""
                    }
                }
                .disabled(isBusy)
                ForEach(report.reviews.reversed()) { review in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(review.decision.capitalized).fontWeight(.medium)
                        if let note = review.note { Text(note) }
                        Text(Format.moment(review.createdAt)).font(.caption).foregroundStyle(.secondary)
                    }
                    .textSelection(.enabled)
                }
            }
        }
    }

    private var isBusy: Bool { isSaving || (journal.value == nil && journal.problem == nil) }

    private func decisions(_ label: String, _ choice: Binding<Decision>) -> some View {
        Picker(label, selection: choice) { ForEach(Decision.allCases) { Text($0.title).tag($0) } }
    }

    private func text(_ label: String, _ value: Binding<String>) -> some View {
        TextField(label, text: Binding { value.wrappedValue } set: { value.wrappedValue = String($0.prefix(4000)) }, prompt: Text(label), axis: .vertical)
            .labelsHidden()
            .lineLimit(2...6)
    }

    private func save(_ method: String, _ parameters: [String: Parameter?], then done: @escaping () -> Void = {}) {
        problem = nil
        isSaving = true
        Task {
            do {
                let _: JSONValue = try await engine.call(method, parameters)
                done()
                await journal.load { try await engine.call("analyses.journal", ["id": id]) }
                await refresh()
            } catch {
                problem = error.localizedDescription
            }
            isSaving = false
        }
    }
}
