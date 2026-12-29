import Foundation

/// The New Analysis form.
struct AnalysisDraft: Equatable {
    enum Kind: String, CaseIterable, Identifiable {
        case claim = "custom_claim", address = "polymarket_url", marketID = "polymarket_market_id"
        var id: Self { self }
        var title: String {
            switch self {
            case .claim: "Claim"
            case .address: "Polymarket Address"
            case .marketID: "Market ID"
            }
        }
        var placeholder: String {
            switch self {
            case .claim: "Will the Fed cut rates by June 2027?"
            case .address: "https://polymarket.com/event/…"
            case .marketID: "Enter a numeric market ID"
            }
        }
        var help: String {
            switch self {
            case .claim: "Use a Yes/No question with a clear deadline."
            case .address:
                "Paste a full Polymarket address. For events with several markets, select a specific outcome first."
            case .marketID: "Use the number shown in the market details."
            }
        }
        var limit: Int { self == .claim ? 500 : self == .marketID ? 255 : 2048 }
    }

    static let examples = [
        "Will the Federal Reserve cut interest rates by June 2027?",
        "Will Bitcoin reach $100,000 by December 31, 2027?",
    ]

    var kind = Kind.claim { didSet { if kind != oldValue { forgetMatches() } } }
    private var texts: [Kind: String] = [:]
    var template: Template?
    var deadline = ""
    var premium = false
    /// Nil until the user decides. Official events do not need X.
    private var liveX: Bool?
    var linksMarket = true { didSet { if linksMarket != oldValue { forgetMatches() } } }

    private(set) var matches: MarketCandidates?
    var selected: String?

    /// What the user typed. Changing it makes earlier matches worthless.
    var text: String {
        get { texts[kind] ?? "" }
        set {
            guard newValue != text else { return }
            texts[kind] = String(newValue.prefix(kind.limit))
            forgetMatches()
        }
    }
    var value: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var usesLiveX: Bool {
        get { liveX ?? (template != .officialEvent) }
        set { liveX = newValue }
    }

    var isValid: Bool {
        switch kind {
        case .claim: value.count >= 5
        case .marketID: value.wholeMatch(of: /[0-9]+/) != nil
        case .address: value.wholeMatch(of: /https?:\/\/(www\.)?polymarket\.com\/\S+/.ignoresCase()) != nil
        }
    }

    mutating func forgetMatches() { (matches, selected) = (nil, nil) }

    /// Matches count only for the claim they were found for.
    mutating func show(_ found: MarketCandidates, for claim: String) {
        guard kind == .claim, linksMarket, claim == value else { return }
        matches = found
        selected = found.autoLink ? found.candidates.first?.marketId : nil
    }

    var matchNote: String? {
        guard let matches else { return nil }
        if matches.candidates.isEmpty { return "No close match found. You can still research this claim." }
        return matches.autoLink ? "Review the selected market and its deadline before starting."
            : "Select a market only if it resolves the same question. Leaving it unselected keeps this run unlinked."
    }

    /// The parameters of `analyses.create`.
    var parameters: [String: Parameter?] {
        var sent: [String: Parameter?] = [
            kind.rawValue: .text(value), "include_premium": .flag(premium),
            "include_live_x_intelligence": .flag(usesLiveX), "template_requested": template.map { .text($0.rawValue) },
        ]
        let deadline = deadline.trimmingCharacters(in: .whitespacesAndNewlines)
        if !deadline.isEmpty { sent["deadline_text"] = .text(deadline) }
        if kind == .claim {
            if let selected { sent["confirmed_polymarket_market_id"] = .text(selected) }
            let declined = matches?.candidates.isEmpty == false && selected == nil
            if !linksMarket || declined { sent["skip_market_lookup"] = true }
        }
        return sent
    }
}
