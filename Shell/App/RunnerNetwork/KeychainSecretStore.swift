import Foundation
import Security
import JarvisKit

// Compiled into the app and into the runner (project.yml, App/RunnerNetwork).

/// The names Jarvis's secrets are kept under. They are labels inside an app's own part of the
/// Keychain (the app and the runner each have theirs); they are not bundle ids, so they stay the
/// same under whatever id Jarvis is installed.
enum KeychainService {
    static let remote = "jarvis.remote"
    static let controller = "jarvis.controller"
    /// The key the app and the runner share, in each one's own part.
    static let runner = "jarvis.runner"
}

/// Secrets in the Keychain: a generic password per key, readable after the first unlock (so
/// remote control works while the phone is locked), never synchronized, never written anywhere
/// else. Errors carry the OSStatus only, never the value.
struct KeychainSecretStore: SecretStore {
    struct KeychainError: Error, CustomStringConvertible {
        var status: OSStatus
        var description: String { "Keychain error \(status)" }
    }

    var service = KeychainService.remote

    private func base(_ key: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecAttrSynchronizable as String: false,
        ]
    }

    func read(_ key: String) throws -> String? {
        var query = base(key)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = item as? Data, let text = String(data: data, encoding: .utf8) else {
            throw KeychainError(status: status)
        }
        return text
    }

    func write(_ key: String, _ value: String) throws {
        let data = Data(value.utf8)
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        let status = SecItemUpdate(base(key) as CFDictionary, attributes as CFDictionary)
        if status == errSecSuccess { return }
        guard status == errSecItemNotFound else { throw KeychainError(status: status) }
        var add = base(key)
        add.merge(attributes) { _, new in new }
        let added = SecItemAdd(add as CFDictionary, nil)
        guard added == errSecSuccess else { throw KeychainError(status: added) }
    }

    func delete(_ key: String) throws {
        let status = SecItemDelete(base(key) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw KeychainError(status: status) }
    }
}
