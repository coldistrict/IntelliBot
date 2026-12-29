import Foundation
import Security

/// API keys kept in the login Keychain. A key saved here is used instead of the one in the settings file.
enum Keys {
    static let service = ProcessInfo.processInfo.environment["INTELLIBOT_KEYCHAIN"] ?? "IntelliBot"
    static let names = [
        (name: "OPENAI_API_KEY", title: "OpenAI"), (name: "XAI_API_KEY", title: "xAI (Grok)"),
        (name: "TAVILY_API_KEY", title: "Tavily search"), (name: "FRED_API_KEY", title: "FRED"),
    ]

    private static func item(_ name: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service, kSecAttrAccount as String: name]
    }

    static func read(_ name: String) -> String? {
        var query = item(name)
        query[kSecReturnData as String] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data
        else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func all() -> [String: String] {
        Dictionary(uniqueKeysWithValues: names.compactMap { key in read(key.name).map { (key.name, $0) } })
    }

    /// An empty value removes the saved key. The answer is `nil`, or the reason it failed.
    static func save(_ name: String, _ value: String) -> String? {
        let removed = SecItemDelete(item(name) as CFDictionary)
        var status = removed == errSecItemNotFound ? errSecSuccess : removed
        if !value.isEmpty {
            var new = item(name)
            new[kSecValueData as String] = Data(value.utf8)
            status = SecItemAdd(new as CFDictionary, nil)
        }
        if status == errSecSuccess { return nil }
        return SecCopyErrorMessageString(status, nil) as String? ?? "Error \(status)"
    }
}
