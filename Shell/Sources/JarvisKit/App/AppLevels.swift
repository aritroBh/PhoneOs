import Foundation
import JarvisCore

/// The owner's levels by app, found as the core finds them (`matching_rule` in `jarvis_safety`):
/// by the longest id that fits, in any capitals; of two entries for one id the stricter counts.
/// The owner may type an id by hand, and `com.apple.maps` is the app `com.apple.Maps`: compared
/// letter by letter, the Apps screen showed Denied while the core went by the other entry.
struct AppLevels {
    private let entries: [String: AppTrust]

    init(_ all: [AppTrust]) {
        entries = Dictionary(all.map { ($0.key, $0) }, uniquingKeysWith: { $1.level.freedom < $0.level.freedom ? $1 : $0 })
    }

    /// The entry for this very app.
    func entry(for bundleId: String) -> AppTrust? { entries[AppTrust.key(bundleId)] }

    /// The entry that counts for an app: its own, else the one with the longest id that this one
    /// goes on after, at a dot.
    func covering(_ bundleId: String) -> AppTrust? {
        var id = AppTrust.key(bundleId)[...]
        while !id.isEmpty {
            if let entry = entries[String(id)] { return entry }
            id = id.lastIndex(of: ".").map { id[..<$0] } ?? ""
        }
        return nil
    }

    /// The catalog's proposal for `app` that applies beside these entries, `nil` when none does.
    /// An entry for this very id is the owner's word and ends it. A wider one (`com`, `com.bank`)
    /// ends it only when it is stricter: the owner did not say of this app that it may be opened,
    /// and a restored file must not unlock a password manager by naming everything around it.
    func suggestion(for app: KnownApp) -> TrustLevelOption? {
        guard let level = app.suggestedTrust, entry(for: app.bundleId) == nil else { return nil }
        return level.freedom <= (covering(app.bundleId)?.level ?? .guarded).freedom ? level : nil
    }

    /// The level the core gets for `bundleId`, `nil` when there is none.
    func level(for bundleId: String) -> TrustLevelOption? {
        KnownApps.app(bundleId).flatMap(suggestion(for:)) ?? covering(bundleId)?.level
    }
}

extension AppTrust {
    /// What the ids of one app have in common, however they are typed: the id as the core reads
    /// it, in small letters. (What the core reads as no id at all, `*`, stands for itself.)
    static func key(_ bundleId: String) -> String {
        let id = BackupSettings.id(bundleId)
        return (id.isEmpty ? bundleId : id).lowercased()
    }

    var key: String { Self.key(bundleIdPrefix) }

    /// The name in small letters; empty when the entry has only its id for one.
    private var ownName: String {
        Self.key(name) == key ? "" : name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    /// `all` with one entry for one app: the strictest. A file can hold an app twice, under its id
    /// in two spellings. Only of a denied app an entry with another name stays as well: the core
    /// refuses to open an app by the name of a denied entry too.
    static func merged(_ all: [AppTrust]) -> [AppTrust] {
        let levels = AppLevels(all)
        let strictest = all.filter { $0.level == levels.entry(for: $0.bundleIdPrefix)?.level }
        let named = Set(strictest.filter { $0.level == .denied && !$0.ownName.isEmpty }.map(\.key))
        var seen: Set<[String]> = []
        return strictest.filter { entry in
            guard named.contains(entry.key) else { return seen.insert([entry.key]).inserted }
            return !entry.ownName.isEmpty && seen.insert([entry.key, entry.ownName]).inserted
        }
    }
}

extension JarvisSettings {
    /// Sets the level of one app: in its entry, however the id is spelled there, else in a new one.
    public mutating func setTrust(_ level: TrustLevelOption, for bundleId: String, name: String? = nil) {
        let key = AppTrust.key(bundleId)
        let own = appTrust.indices.filter { appTrust[$0].key == key }
        if own.isEmpty {
            appTrust.append(AppTrust(bundleIdPrefix: bundleId, name: name ?? bundleId, level: level))
        } else {
            for i in own { appTrust[i].level = level }
            appTrust = AppTrust.merged(appTrust)
        }
    }

    /// Adds an app to the owner's list, unless it is there already, in whatever spelling.
    public mutating func addApp(_ bundleId: String, name: String, level: TrustLevelOption) {
        let id = bundleId.trimmingCharacters(in: .whitespaces)
        guard !id.isEmpty, AppLevels(appTrust).entry(for: id) == nil else { return }
        let name = name.trimmingCharacters(in: .whitespaces)
        appTrust.append(AppTrust(bundleIdPrefix: id, name: name.isEmpty ? id : name, level: level))
    }

    /// The level that counts for `bundleId` among those the owner set, `nil` when none does.
    public func trust(for bundleId: String) -> TrustLevelOption? { AppLevels(appTrust).covering(bundleId)?.level }
}
