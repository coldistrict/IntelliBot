import Foundation

struct ProviderStatus: Decodable, Sendable {
    var openaiConfigured: Bool
    var grokConfigured: Bool
    var searchConfigured: Bool
    var fredConfigured: Bool
    var premiumSessionAvailable: Bool

    struct Row: Identifiable {
        /// The name in the answer of a key check. The other services are not checked.
        var provider: String?
        var name: String
        var purpose: String
        var isConfigured: Bool
        var id: String { name }
    }

    var rows: [Row] {
        [
            Row(provider: "openai", name: "OpenAI", purpose: "Rules, evidence and research summaries", isConfigured: openaiConfigured),
            Row(provider: "grok", name: "Grok", purpose: "Evidence review and optional X search", isConfigured: grokConfigured),
            Row(provider: "search", name: "Tavily", purpose: "Web search and source discovery", isConfigured: searchConfigured),
            Row(name: "FRED", purpose: "Optional economic data", isConfigured: fredConfigured),
            Row(name: "Premium session", purpose: "Optional publisher access", isConfigured: premiumSessionAvailable),
        ]
    }
}

struct ProviderCheck: Decodable, Sendable {
    var provider: String
    var status: String
    var model: String?

    var title: String {
        switch status {
        case "accepted": "Key accepted"
        case "not_configured": "Not configured"
        case "rejected": "Key rejected"
        case "limited": "Access limited"
        case "model_missing": "Model unavailable"
        default: "Check unavailable"
        }
    }
    var tone: Tone { status == "accepted" ? .good : status == "not_configured" ? .plain : .bad }
}

struct Billing: Decodable, Sendable {
    struct Item: Decodable, Sendable {
        var provider: String
        var status: String
        var balanceType: String
        var creditBalanceUsd: Double?
        var spentMonthUsd: Double?
        var budgetUsd: Double?
        var remainingUsd: Double?
        var message: String
        var setupFields: [String]
        var dashboardUrl: String

        var name: String { provider == "openai" ? "OpenAI" : "Grok (xAI)" }
        var isAvailable: Bool { status == "available" }

        var badge: (text: String, tone: Tone) {
            switch (status, balanceType) {
            case ("error", _): ("Needs attention", .bad)
            case ("setup_required", _): ("Setup needed", .caution)
            case (_, "exact"): ("Exact balance", .good)
            case (_, "estimated"): ("Estimate", .plain)
            default: ("Live usage", .plain)
            }
        }

        /// An estimate is never presented as the balance.
        var headline: (label: String, value: String) {
            if provider == "openai", balanceType == "estimated" { return ("Estimated remaining", Format.money(remainingUsd)) }
            guard isAvailable else { return ("Billing connection", "Not connected") }
            return provider == "openai" ? ("Spent this month", Format.money(spentMonthUsd))
                : ("Prepaid credits left", Format.money(creditBalanceUsd))
        }
    }
    var openai: Item
    var grok: Item
    var refreshedAt: Date
}
