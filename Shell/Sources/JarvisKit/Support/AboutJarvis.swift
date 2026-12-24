import Foundation

/// Which build is installed: what Control > About says, and what a report about a problem needs.
public struct JarvisBuild: Equatable, Sendable {
    /// The app's version, "0.1.0".
    public let version: String
    /// The commit it was made from, with a "+" when files had been changed since; nil when the
    /// build did not say. `scripts/bootstrap.sh` puts it into the app's Info.plist.
    public let commit: String?

    public init(info: [String: Any]?) {
        version = info?["CFBundleShortVersionString"] as? String ?? "unknown"
        let said = (info?["JarvisCommit"] as? String ?? "").trimmingCharacters(in: .whitespaces)
        // Xcode leaves "$(NAME)" where a setting is missing.
        commit = said.isEmpty || said.hasPrefix("$") ? nil : said
    }

    /// "0.1.0 (e7bf508)"
    public var words: String { commit.map { "\(version) (\($0))" } ?? version }
}

/// An open-source part inside the app, with the licence its authors ask to be passed on.
/// `tools/open-source.py` writes the list; CI checks that it is up to date.
public struct OpenSourcePart: Codable, Equatable, Identifiable, Sendable {
    public let name: String
    public let version: String
    /// The licence it is used under, by its SPDX name ("MIT").
    public let licence: String
    /// The web address of its source.
    public let source: String
    public let text: String

    public var id: String { "\(name) \(version)" }

    public static func list(from data: Data) throws -> [OpenSourcePart] {
        try JSONDecoder().decode([OpenSourcePart].self, from: data)
    }
}
