import Foundation
import JarvisCore

/// The apps Jarvis knows about with an index by bundle id. Made when the owner's trust list or
/// the tools change, not when something is drawn: a list of skills asks for several names a row.
public struct AppDirectory: Sendable, Equatable {
    /// As `AppAccessCatalog` orders them.
    public let apps: [AppAccess]
    /// The apps' names by their bundle ids.
    public let names: [String: String]
    /// The same by `AppTrust.key`: the owner may have typed an id in other capitals.
    private let byKey: [String: String]

    public init() {
        apps = []
        names = [:]
        byKey = [:]
    }

    public init(settings: JarvisSettings, knownApps: [AppInfo], tools: [ToolSpec], coreDeniedApps: [String]) {
        apps = AppAccessCatalog.make(settings: settings, knownApps: knownApps, tools: tools, coreDeniedApps: coreDeniedApps)
        names = Dictionary(apps.map { ($0.bundleId, $0.name) }, uniquingKeysWith: { first, _ in first })
        byKey = Dictionary(apps.map { (AppTrust.key($0.bundleId), $0.name) }, uniquingKeysWith: { first, _ in first })
    }

    /// The app's name, its bundle id when it is not known.
    public func name(of bundleId: String) -> String {
        names[bundleId] ?? byKey[AppTrust.key(bundleId)] ?? KnownApps.name(of: bundleId) ?? bundleId
    }

    /// Whether the app has a row in Apps, in whatever capitals the owner typed its id.
    public func lists(_ bundleId: String) -> Bool { byKey[AppTrust.key(bundleId)] != nil }
}
