import Foundation

/// What a running Jarvis process can say about the package it runs from. Every field is a
/// fact of that package, sealed by its signature: nothing here comes from a screen, from the
/// network or from another app.
public struct JarvisBundleFacts: Sendable, Equatable {
    /// The Info.plist key that keeps `JARVIS_BUNDLE_ID` (Shell/Config/Jarvis.xcconfig) as it
    /// was when the package was built. A tool that signs the package again changes its bundle
    /// id and leaves this key alone.
    public static let builtIdKey = "JarvisBuiltBundleId"

    /// The id the system reports for the running app. Empty when it reports none.
    public var running: String
    /// Jarvis's id when the package was built (`builtIdKey`). Empty when the key is missing.
    public var built: String
    /// The team that signed the package (`ProvisioningProfile.team`). `nil` when the package
    /// has no profile (the simulator) or the profile does not name exactly one team.
    public var team: String?

    public init(running: String, built: String, team: String?) {
        self.running = running
        self.built = built
        self.team = team
    }

    /// Reads the facts: the running app's id and profile from `app`, the built id from
    /// `builtIdIn`. They are the same bundle in the Jarvis app; in a runner app the built id is
    /// in the test bundle, because Xcode makes the app around it.
    public init(app: Bundle, builtIdIn: Bundle) {
        self.init(
            running: app.bundleIdentifier ?? "",
            built: builtIdIn.object(forInfoDictionaryKey: Self.builtIdKey) as? String ?? "",
            team: app.url(forResource: ProvisioningProfile.name, withExtension: ProvisioningProfile.type)
                .flatMap { try? Data(contentsOf: $0) }
                .flatMap(ProvisioningProfile.team(in:))
        )
    }
}

/// The ids of Jarvis's own apps on this phone, worked out inside one of them.
///
/// The app and its runner have to name each other exactly: the runner hands its key to the app
/// it launches, and the app treats the ids listed here as its own. Two ways of signing are
/// known, and each is one exact comparison of the running id with the id it was built with:
/// - **as built**: Xcode, and tools that leave ids alone. `<built>`, `<built>.runner.xctrunner`.
///   Not under the id in the source (`publicId`) once somebody signed the package.
/// - **the signer's team added at the end**: iloader, SideStore and AltStore sign every app as
///   `<id>.<team>`, so the runner becomes `<built>.runner.xctrunner.<team>`. The team is not
///   read off the id: it must be the one in the package's own provisioning profile.
///
/// Any other running id (one typed into the tool by hand, or a package of somebody else) gives
/// `nil`. Nothing is guessed from a prefix or a pattern: another app may have any id it likes.
public struct JarvisBundleIds: Sendable, Equatable {
    /// Which of Jarvis's own apps is running.
    public enum Part: Sendable, CaseIterable {
        /// The Jarvis app.
        case app
        /// The app Xcode builds around the `JarvisRunner` test bundle.
        case runner
        /// The app Xcode builds around the `JarvisUITests` test bundle.
        case uiTests

        /// What the build adds to `JARVIS_BUNDLE_ID` for this app: the target's own ending
        /// (Shell/project.yml) and, for a UI-test target, Xcode's `.xctrunner`.
        public var ending: String {
            switch self {
            case .app: ""
            case .runner: ".runner.xctrunner"
            case .uiTests: ".uitests.xctrunner"
            }
        }
    }

    /// Jarvis's id in the source (`JARVIS_BUNDLE_ID` in Shell/Config/Jarvis.xcconfig). Everybody
    /// can read it, and whoever registers it first has it, for an app in the store too. So on an
    /// iPhone nothing says that the app under this id is Jarvis.
    static let publicId = "dev.jarvis.app"

    public let app: String
    public let runner: String
    public let uiTests: String

    /// The ids, when `facts` come from the running `part` and match one of the two known ways
    /// of signing; `nil` otherwise.
    public init?(_ facts: JarvisBundleFacts, runningAs part: Part) {
        guard !facts.built.isEmpty else { return nil }
        let asBuilt = facts.built + part.ending
        let added: String
        if facts.running == asBuilt {
            // A package without a team was not signed for an iPhone: the simulator.
            guard facts.team == nil || facts.built != Self.publicId else { return nil }
            added = ""
        } else if let team = facts.team, facts.running == asBuilt + "." + team {
            added = "." + team
        } else {
            return nil
        }
        app = facts.built + Part.app.ending + added
        runner = facts.built + Part.runner.ending + added
        uiTests = facts.built + Part.uiTests.ending + added
    }
}

/// The provisioning profile inside a signed package: which team signed it, until when it runs, and
/// what it allows.
public enum ProvisioningProfile {
    /// The profile's file in an app package: `embedded.mobileprovision`.
    public static let name = "embedded"
    public static let type = "mobileprovision"

    /// The property list in the file, which is a signed message that carries it as plain XML.
    /// Its signature is not checked here: the system checked it, and the package around it,
    /// before it ran.
    private static func list(in profile: Data) -> [String: Any]? {
        guard let start = profile.range(of: Data("<?xml".utf8)),
              let end = profile.range(of: Data("</plist>".utf8), options: .backwards),
              start.lowerBound < end.lowerBound else { return nil }
        return try? PropertyListSerialization.propertyList(
            from: profile.subdata(in: start.lowerBound..<end.upperBound), format: nil
        ) as? [String: Any]
    }

    /// `ExpirationDate`: from then on iOS no longer opens the app. `nil` when the file cannot be
    /// read or names no date.
    public static func end(in profile: Data) -> Date? {
        list(in: profile)?["ExpirationDate"] as? Date
    }

    /// The team in `TeamIdentifier`. `nil` when the file cannot be read, or names no team or
    /// more than one, or something that is not a team id (ten capital letters and digits).
    public static func team(in profile: Data) -> String? {
        guard let list = list(in: profile),
              let teams = list["TeamIdentifier"] as? [String], teams.count == 1, let team = teams.first,
              team.utf8.count == 10,
              team.utf8.allSatisfy({ (UInt8(ascii: "A")...UInt8(ascii: "Z")).contains($0) || (UInt8(ascii: "0")...UInt8(ascii: "9")).contains($0) })
        else { return nil }
        return team
    }

    /// Whether the profile lets the app have the entitlement `name`; `nil` when it cannot be read.
    public static func allows(_ name: String, in profile: Data) -> Bool? {
        guard let entitlements = list(in: profile)?["Entitlements"] as? [String: Any] else { return nil }
        return entitlements[name] as? Bool ?? false
    }
}
