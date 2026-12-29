import SwiftUI

/// The picture of a market, or a chart symbol.
struct MarketImage: View {
    let address: String?
    var size: CGFloat = 32

    var body: some View {
        AsyncImage(url: marketImage(address)) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Image(systemName: "chart.xyaxis.line").foregroundStyle(.tint)
                .frame(width: size, height: size)
                .background(.tint.opacity(0.12))
        }
        .frame(width: size, height: size)
        .clipShape(.rect(cornerRadius: size / 4))
        .accessibilityHidden(true)
    }
}

struct SaveButton: View {
    let market: Bookmark
    @Environment(AppModel.self) private var app

    var body: some View {
        let isSaved = app.bookmarks.contains(market.id)
        let title = isSaved ? "Remove from Saved Markets" : "Save Market"
        Button(title, systemImage: isSaved ? "bookmark.fill" : "bookmark") { app.bookmarks.toggle(market) }
            .help(title)
    }
}

struct PriceChange: View {
    let value: Double?

    var body: some View {
        Text(Format.change(value))
            .foregroundStyle((value ?? 0) == 0 ? AnyShapeStyle(.secondary) : AnyShapeStyle(Tone(value).color))
            .monospacedDigit()
            .help("Change in percentage points over 24 hours")
    }
}

/// What the likelier side would pay at the current price.
struct HighChanceReturnView: View {
    let result: HighChanceReturn
    let settings: ReturnSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Badge(result.qualifies ? "Higher-chance return" : "Below return rule", result.qualifies ? .caution : .plain)
                Spacer()
                Text("Market prices only").font(.caption).foregroundStyle(.secondary)
            }
            if result.qualifies, let side = result.side {
                Text("\(side.title) · \(Format.percent(result.chance)) implied").font(.headline)
                Columns(minimum: 130, spacing: 14) {
                    Figure("Est. profit if correct", Format.money(result.profit))
                    Figure("Maximum loss", Format.money(result.maximumLoss))
                    Figure("Buy price", Format.percent(result.price))
                    Figure("Settings", "\(Format.shortMoney(settings.stake)) at \(Format.percent(settings.minimumChance)) or more")
                }
                Text("Includes a 1% execution allowance. Fees and price movement can reduce the return. You could lose the full stake.")
                    .font(.callout).foregroundStyle(.secondary)
            } else {
                if let side = result.side { Text("Closest: \(side.title), \(Format.percent(result.chance))").font(.headline) }
                Text(result.reason).font(.callout).foregroundStyle(.secondary)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
