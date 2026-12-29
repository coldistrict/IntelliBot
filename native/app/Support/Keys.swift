import Foundation
import Security

/// API keys kept in the login Keychain. A key saved here is used instead of the one in the settings file.
@MainActor
enum Keys {
    static let service = ProcessInfo.processInfo.environment["INTELLIBOT_KEYCHAIN"] ?? "IntelliBot"
    static let names = [
        (name: "OPENAI_API_KEY", title: "OpenAI"), (name: "XAI_API_KEY", title: "xAI (Grok)"),
        (name: "TAVILY_API_KEY", title: "Tavily search"), (name: "FRED_API_KEY", title: "FRED"),
    ]

    /// Read once, at the first use. Each reading can show a password dialog.
    static var saved = SavedKeys(names: names.map(\.name), in: keychain)

    private static let keychain = Keychain(
        read: { name in
            var query = item(name)
            query[kSecReturnData as String] = true
            var found: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &found)
            if status == errSecItemNotFound { return .missing }
            guard status == errSecSuccess, let data = found as? Data, let text = String(data: data, encoding: .utf8)
            else { return .refused }
            return .value(text)
        },
        write: { name, text in
            let value = [kSecValueData as String: Data(text.utf8)]
            var status = SecItemUpdate(item(name) as CFDictionary, value as CFDictionary)
            if status == errSecItemNotFound {
                status = SecItemAdd(item(name).merging(value) { $1 } as CFDictionary, nil)
            }
            return problem(status)
        },
        delete: { name in
            let status = SecItemDelete(item(name) as CFDictionary)
            return status == errSecItemNotFound ? nil : problem(status)
        })

    private static func item(_ name: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service, kSecAttrAccount as String: name]
    }

    private static func problem(_ status: OSStatus) -> String? {
        if status == errSecSuccess { return nil }
        return SecCopyErrorMessageString(status, nil) as String? ?? "Error \(status)"
    }
}
