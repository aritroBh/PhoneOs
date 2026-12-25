import Foundation
import JarvisCore

/// One app on the Apps screen: the ways Jarvis can get into it (PLAN §2.3 / §2.7), from
/// what this build really has, and the owner's trust level.
public struct AppAccess: Sendable, Equatable, Identifiable {
    /// The three ways into an app, cheapest first in the router, listed in screen order.
    public enum Way: String, Sendable, CaseIterable {
        /// Through the screen, by the runner (any app the policy lets Jarvis open).
        case screen
        /// App actions: registered tools of the Shortcuts / App Intents tier for this app.
        case appActions
        /// Direct: registered native tools (system frameworks) for this app.
        case direct

        public var title: String {
            switch self {
            case .screen: "Screen"
            case .appActions: "App actions"
            case .direct: "Direct"
            }
        }
    }

    public var bundleId: String
    public var name: String
    /// The owner's level (longest matching prefix), else the catalog's suggested one (both
    /// reach the core), `nil` when there is neither: the core then treats the app as Guarded
    /// and asks the first time.
    public var trust: TrustLevelOption?
    /// The core's own deny list covers this app (never opened, whatever the settings say).
    public var deniedByCore: Bool
    /// Names of registered tools that act in this app as app actions.
    public var appActions: [String]
    /// Names of registered native tools that act in this app.
    public var directTools: [String]
    /// The group of Connections that has tools for this app.
    public var connection: ConnectionGroup?
    /// The owner has it on. (Without tools all the same, iOS does not allow it.)
    public var connectionIsOn = false

    public var id: String { bundleId }

    /// Whether the screen way is open: not denied by the owner or the core.
    public var screen: Bool { trust != .denied && !deniedByCore }

    public func has(_ way: Way) -> Bool {
        switch way {
        case .screen: screen
        case .appActions: !appActions.isEmpty && screen
        case .direct: !directTools.isEmpty && screen
        }
    }

    /// What each tool way is good for in this app, in the owner's words.
    public func words(for way: Way) -> String {
        let tools = way == .direct ? directTools : way == .appActions ? appActions : []
        if !tools.isEmpty {
            let steps = tools.map { ToolWording.step($0) ?? $0 }
            return (steps.prefix(1) + steps.dropFirst().map { $0.prefix(1).lowercased() + $0.dropFirst() }).joined(separator: ", ") + "."
        }
        guard way == .direct, let connection else { return "None for this app." }
        return connectionIsOn ? "Stopped by iOS. See \(connection.title) in Connections." : "Off. You can turn \(connection.title) on in Connections."
    }

    /// The open ways, for VoiceOver ("Ways in: screen, app actions").
    public var waysDescription: String {
        let open = Way.allCases.filter(has).map { $0.title.lowercased() }
        return open.isEmpty ? "No way in" : "Ways in: " + open.joined(separator: ", ")
    }
}

extension AppAccess {
    /// The apps a skill's form lists: those Jarvis may open, and those the skill names (`chosen`)
    /// although the owner has denied them since or Jarvis no longer knows them. What the form
    /// does not list cannot be taken out of the skill.
    public static func forSkill(_ apps: [AppAccess], naming chosen: [String]) -> [AppAccess] {
        let known = Set(apps.map(\.bundleId))
        return apps.filter { $0.screen || chosen.contains($0.bundleId) }
            + chosen.filter { !known.contains($0) }.map {
                AppAccess(bundleId: $0, name: KnownApps.name(of: $0) ?? $0, deniedByCore: false, appActions: [], directTools: [])
            }
    }
}

/// Builds the Apps list from data the app really has: the owner's trust list, the apps the
/// agent knows by name, and the registered tools that declare an app. Nothing is invented:
/// an app shows "app actions" or "direct" only when such a tool is registered.
public enum AppAccessCatalog {
    public static func make(
        settings: JarvisSettings,
        knownApps: [AppInfo],
        tools: [ToolSpec],
        coreDeniedApps: [String] = []
    ) -> [AppAccess] {
        // One row for one app, whatever capitals the owner typed its id in: two rows could show
        // two levels, and the core applies one. The id is shown as the phone spells it.
        let known = Dictionary((knownApps.map(\.bundleId) + tools.compactMap(\.app)).map { (AppTrust.key($0), $0) },
                               uniquingKeysWith: { first, _ in first })
        var order: [String] = []
        var ids: [String: String] = [:]
        var names: [String: String] = [:]
        func add(_ id: String, _ name: String?) {
            let id = id.trimmingCharacters(in: .whitespaces)
            guard !id.isEmpty else { return }
            let key = AppTrust.key(id)
            if ids[key] == nil {
                order.append(key)
                ids[key] = known[key] ?? KnownApps.app(id)?.bundleId ?? id
            }
            // An app the owner added without a name has its id for one.
            if names[key] == nil, let name, !name.isEmpty, name != id { names[key] = name }
        }
        for trust in settings.appTrust { add(trust.bundleIdPrefix, trust.name) }
        for app in knownApps { add(app.bundleId, app.name) }
        for tool in tools { if let app = tool.app { add(app, KnownApps.name(of: app)) } }

        /// Ignoring capitals, as `key` does.
        func matches(_ key: String, _ prefix: String) -> Bool {
            key == prefix || key.hasPrefix(prefix + ".")
        }
        let levels = settings.levels
        let denied = coreDeniedApps.map(AppTrust.key)
        let toolKeys = tools.map { $0.app.map(AppTrust.key) }
        let groups = ConnectionGroup.allCases.map { ($0, $0.app.map(AppTrust.key)) }
        return order.map { key in
            let id = ids[key] ?? key
            let own = zip(tools, toolKeys).filter { _, app in app.map { matches($0, key) || matches(key, $0) } ?? false }.map(\.0)
            let connection = groups.first { $0.1 == key }?.0
            return AppAccess(
                bundleId: id,
                name: names[key] ?? KnownApps.name(of: id) ?? id,
                trust: levels.level(for: id),
                deniedByCore: denied.contains { matches(key, $0) },
                appActions: own.filter { $0.tier == .shortcut }.map(\.name),
                directTools: own.filter { $0.tier == .native }.map(\.name),
                connection: connection,
                connectionIsOn: connection.map(settings.connections.isOn) ?? false
            )
        }
    }
}
