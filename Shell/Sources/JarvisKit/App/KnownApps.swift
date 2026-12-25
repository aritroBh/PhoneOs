import Foundation
import JarvisCore

/// One app of the catalog (`KnownAppData.table`).
public struct KnownApp: Sendable, Equatable, Identifiable {
    public var bundleId: String
    /// The name under the Home Screen icon.
    public var name: String
    /// Other names people say for it.
    public var aliases: [String]
    /// The catalog's group, such as `messaging`.
    public var category: String

    public var id: String { bundleId }

    public init(bundleId: String, name: String, aliases: [String] = [], category: String) {
        self.bundleId = bundleId
        self.name = name
        self.aliases = aliases
        self.category = category
    }

    /// The level proposed for this app while the owner has set none: password managers and
    /// authenticators are never opened (as Passwords and Wallet), messaging apps ask before
    /// every action. `nil`: no proposal, so the core's Guarded, which asks the first time.
    public var suggestedTrust: TrustLevelOption? {
        switch category {
        case "passwords", "authenticators": .denied
        case "messaging": .stepByStep
        default: nil
        }
    }
}

/// Apps the agent can open by name.
public enum KnownApps {
    /// The apps every iPhone has, which the core knows outright: it also recognises their
    /// icons on the Home Screen.
    public static let common: [AppInfo] = [
        AppInfo(bundleId: "com.apple.Preferences", name: "Settings"),
        AppInfo(bundleId: "com.apple.mobilesafari", name: "Safari"),
        AppInfo(bundleId: "com.apple.MobileSMS", name: "Messages"),
        AppInfo(bundleId: "com.apple.mobilenotes", name: "Notes"),
        AppInfo(bundleId: "com.apple.mobilecal", name: "Calendar"),
        AppInfo(bundleId: "com.apple.reminders", name: "Reminders"),
        AppInfo(bundleId: "com.apple.mobileslideshow", name: "Photos"),
        AppInfo(bundleId: "com.apple.mobilemail", name: "Mail"),
        AppInfo(bundleId: "com.apple.Maps", name: "Maps"),
        AppInfo(bundleId: "com.apple.mobiletimer", name: "Clock"),
        AppInfo(bundleId: "com.apple.DocumentsApp", name: "Files"),
        AppInfo(bundleId: "com.apple.MobileAddressBook", name: "Contacts"),
        AppInfo(bundleId: "com.apple.mobilephone", name: "Phone"),
        AppInfo(bundleId: "com.apple.Passbook", name: "Wallet"),
        AppInfo(bundleId: "com.apple.Passwords", name: "Passwords"),
    ]

    /// Apps only a native tool reaches: they have a name on the sheet and in Apps, and are not
    /// among those the agent opens by name.
    static let ofTools: [AppInfo] = [
        AppInfo(bundleId: NativeToolSpecs.musicApp, name: "Music"),
        AppInfo(bundleId: NativeToolSpecs.shortcutsApp, name: "Shortcuts"),
    ]

    /// Other places of iOS a task can come through: only for their names, where a past task, a
    /// skill or a question would otherwise show an id. Jarvis does not open them by name.
    static let elsewhere: [AppInfo] = [
        AppInfo(bundleId: "com.apple.springboard", name: "Home Screen"),
        AppInfo(bundleId: "com.apple.AppStore", name: "App Store"),
        AppInfo(bundleId: "com.apple.calculator", name: "Calculator"),
        AppInfo(bundleId: "com.apple.camera", name: "Camera"),
        AppInfo(bundleId: "com.apple.compass", name: "Compass"),
        AppInfo(bundleId: "com.apple.facetime", name: "FaceTime"),
        AppInfo(bundleId: "com.apple.findmy", name: "Find My"),
        AppInfo(bundleId: "com.apple.Health", name: "Health"),
        AppInfo(bundleId: "com.apple.Home", name: "Home"),
        AppInfo(bundleId: "com.apple.iBooks", name: "Books"),
        AppInfo(bundleId: "com.apple.news", name: "News"),
        AppInfo(bundleId: "com.apple.podcasts", name: "Podcasts"),
        AppInfo(bundleId: "com.apple.stocks", name: "Stocks"),
        AppInfo(bundleId: "com.apple.tips", name: "Tips"),
        AppInfo(bundleId: "com.apple.Translate", name: "Translate"),
        AppInfo(bundleId: "com.apple.tv", name: "TV"),
        AppInfo(bundleId: "com.apple.VoiceMemos", name: "Voice Memos"),
        AppInfo(bundleId: "com.apple.weather", name: "Weather"),
    ]

    /// The display name of an app Jarvis knows, by its id in whatever capitals.
    public static func name(of bundleId: String) -> String? { names[AppTrust.key(bundleId)] }

    private static let names: [String: String] = Dictionary(
        (common + ofTools + elsewhere).map { (AppTrust.key($0.bundleId), $0.name) } + all.map { (AppTrust.key($0.bundleId), $0.name) },
        uniquingKeysWith: { first, _ in first }
    )

    /// Whether an app Jarvis knows, other than `bundleId`, is called `name` or has it for an alias.
    static func isCalled(_ name: String, besides bundleId: String) -> Bool {
        let id = AppTrust.key(bundleId)
        return owners[spoken(name)]?.contains { $0 != id } ?? false
    }

    /// The ids behind every name and alias.
    private static let owners: [String: Set<String>] = {
        var out: [String: Set<String>] = [:]
        for app in common + ofTools + elsewhere { out[spoken(app.name), default: []].insert(AppTrust.key(app.bundleId)) }
        for app in all { for name in [app.name] + app.aliases { out[spoken(name), default: []].insert(AppTrust.key(app.bundleId)) } }
        return out
    }()

    /// A name as an owner reads it: its letters and digits, whatever their capitals and accents.
    /// "Whats-App." is WhatsApp to everybody. (A name without any stands for itself.)
    static func spoken(_ name: String) -> String {
        let folded = fold(name), plain = folded.filter { $0.isLetter || $0.isNumber }
        return plain.isEmpty ? folded : plain
    }

    /// The whole catalog in the table's order.
    public static let all: [KnownApp] = KnownAppData.table.split(separator: "\n").compactMap { line in
        let fields = line.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard fields.count == 4 else { return nil }
        return KnownApp(bundleId: fields[1], name: fields[2],
                        aliases: fields[3].split(separator: ",").map(String.init), category: fields[0])
    }

    /// The catalog as the core takes it: names to resolve, never listed in a prompt.
    public static let catalogApps: [CatalogApp] = all.map {
        CatalogApp(bundleId: $0.bundleId, name: $0.name, aliases: $0.aliases)
    }

    private static let byId: [String: KnownApp] = Dictionary(
        all.map { (AppTrust.key($0.bundleId), $0) }, uniquingKeysWith: { first, _ in first }
    )

    /// The catalog's app with this id, in whatever capitals the owner typed it.
    public static func app(_ bundleId: String) -> KnownApp? { byId[AppTrust.key(bundleId)] }

    /// The most results the Apps screen shows for a search.
    public static let searchLimit = 8

    /// Catalog apps for what the owner typed: whole names first, then names or aliases that
    /// start with it, then those that contain it, each in the table's order.
    public static func search(_ query: String, limit: Int = searchLimit) -> [KnownApp] {
        let want = fold(query)
        guard !want.isEmpty else { return [] }
        var ranked: [[KnownApp]] = [[], [], []]
        for app in all {
            let names = ([app.name] + app.aliases).map(fold)
            if names.contains(want) {
                ranked[0].append(app)
            } else if names.contains(where: { $0.hasPrefix(want) }) {
                ranked[1].append(app)
            } else if names.contains(where: { $0.contains(want) }) {
                ranked[2].append(app)
            }
        }
        return Array(ranked.joined().prefix(limit))
    }

    private static func fold(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines)
            .folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
    }
}
