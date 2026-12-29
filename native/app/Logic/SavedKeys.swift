import Foundation

/// What the app does with the Keychain. Tests use an invented one.
struct Keychain {
    enum Answer: Equatable {
        case value(String), missing
        /// There can be an item, but macOS did not show it: the user chose Deny, or the Keychain is locked.
        case refused
    }

    var read: (_ item: String) -> Answer
    /// Adds the item or changes it. The answer is `nil`, or the reason it failed.
    var write: (_ item: String, _ text: String) -> String?
    /// The answer is `nil` when the item is gone, or the reason it failed.
    var delete: (_ item: String) -> String?
}

/// The API keys, all in one Keychain item. After an update macOS asks for the password once per item.
/// Earlier versions had an item per key. The first start moves them.
struct SavedKeys {
    static let item = "API_KEYS"
    private static let refusal =
        "macOS did not let IntelliBot read all saved keys. Quit IntelliBot, open it again and choose Always Allow."
    private static let damage =
        "The saved keys are damaged. Delete “IntelliBot” in the app Keychain Access, open IntelliBot again and enter your keys."

    private(set) var values: [String: String] = [:]
    /// Keys that can exist but were not read. While there are any, nothing may be written without them.
    private(set) var hidden: Set<String> = []
    /// What the user should know about reading or moving the keys.
    private(set) var problem: String?
    /// Items of an earlier version that are still needed.
    private var separate: Set<String> = []
    private let keychain: Keychain

    init(names: [String], in keychain: Keychain) {
        self.keychain = keychain
        switch keychain.read(Self.item) {
        case .value(let text):
            guard let found = Self.keys(in: text) else {
                (hidden, problem) = (Set(names), Self.damage)
                return
            }
            values = found
            // Finish a move that was interrupted. Usually these items are missing, and macOS asks nothing.
            for name in names {
                if let value = found[name], keychain.read(name) == .value(value) { _ = keychain.delete(name) }
            }
        case .refused: (hidden, problem) = (Set(names), Self.refusal)
        case .missing: move(names)
        }
    }

    private mutating func move(_ names: [String]) {
        for name in names {
            switch keychain.read(name) {
            case .value(let value): values[name] = value
            case .refused: hidden.insert(name)
            case .missing: continue
            }
            separate.insert(name)
        }
        if !hidden.isEmpty {
            problem = Self.refusal
        } else if !separate.isEmpty, let reason = write(values) {
            problem = "Your keys work, but IntelliBot could not put them into one Keychain item. \(reason)"
        }
    }

    /// An empty value removes a key. The answer is `nil`, or the reason why the keys were not saved.
    mutating func save(_ changes: [String: String]) -> String? {
        guard hidden.isSubset(of: changes.keys) else { return problem }
        // A removed key must not come back from an item of an earlier version.
        for (name, value) in changes where value.isEmpty {
            if let reason = keychain.delete(name) { return reason }
        }
        return write(values.merging(changes) { $1 }.filter { !$0.value.isEmpty })
    }

    private mutating func write(_ new: [String: String]) -> String? {
        if new.isEmpty {
            if let reason = keychain.delete(Self.item) { return reason }
        } else {
            guard let data = try? JSONEncoder().encode(new) else { return "The keys could not be written as JSON." }
            if let reason = keychain.write(Self.item, String(decoding: data, as: UTF8.self)) { return reason }
            // The separate items go only when the new one is proven to hold every key.
            if !separate.isEmpty, !holds(new) {
                _ = keychain.delete(Self.item)
                return "The Keychain did not return the keys that were written."
            }
        }
        for name in separate { _ = keychain.delete(name) }
        (values, hidden, problem, separate) = (new, [], nil, [])
        return nil
    }

    private func holds(_ keys: [String: String]) -> Bool {
        if case .value(let text) = keychain.read(Self.item) { Self.keys(in: text) == keys } else { false }
    }

    private static func keys(in text: String) -> [String: String]? {
        try? JSONDecoder().decode([String: String].self, from: Data(text.utf8))
    }
}
