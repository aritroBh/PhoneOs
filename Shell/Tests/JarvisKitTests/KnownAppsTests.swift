import Testing
import JarvisCore
@testable import JarvisKit

@Suite struct KnownAppsTests {
    @Test func theTableParsesAndHoldsTheCommonApps() {
        #expect(KnownApps.all.count >= 300)
        let ids = Set(KnownApps.all.map(\.bundleId))
        #expect(KnownApps.common.allSatisfy { ids.contains($0.bundleId) })
        #expect(KnownApps.catalogApps.count == KnownApps.all.count)
    }

    @Test func searchPutsAWholeNameFirstAndFindsAliases() {
        #expect(KnownApps.search("whatsapp").first?.bundleId == "net.whatsapp.WhatsApp")
        #expect(KnownApps.search("twitter").first?.bundleId == "com.atebits.Tweetie2")
        #expect(KnownApps.search("maps").first?.bundleId == "com.apple.Maps")
        #expect(KnownApps.search("  ").isEmpty)
        #expect(KnownApps.search("a").count <= KnownApps.searchLimit)
    }

    @Test func suggestedLevelsReachThePolicyUnderTheOwnersOwn() throws {
        var settings = JarvisSettings()
        var policy = try defaultSessionConfig().policy
        settings.apply(to: &policy)
        func rule(_ id: String) -> AppRule? { policy.appRules.first { $0.bundleIdPrefix == id } }
        #expect(rule("net.whatsapp.WhatsApp")?.level == .stepByStep)
        // Unnamed: its Home Screen icon is not a known one because of the proposal.
        #expect(rule("net.whatsapp.WhatsApp")?.name == nil)
        #expect(rule("com.lastpass.ilastpass")?.level == .denied)
        #expect(rule("com.lastpass.ilastpass")?.name == "LastPass")
        #expect(rule("com.spotify.client") == nil)

        // A wider entry does not unlock it; an entry for the app itself does.
        settings.appTrust.append(AppTrust(bundleIdPrefix: "com", name: "Everything", level: .trusted))
        policy = try defaultSessionConfig().policy
        settings.apply(to: &policy)
        #expect(rule("com.lastpass.ilastpass")?.level == .denied)

        settings.appTrust.append(AppTrust(bundleIdPrefix: "com.lastpass.ilastpass", name: "LastPass", level: .trusted))
        policy = try defaultSessionConfig().policy
        settings.apply(to: &policy)
        #expect(policy.appRules.filter { $0.bundleIdPrefix == "com.lastpass.ilastpass" }.map(\.level) == [.trusted])
    }

    @Test func theAppsScreenShowsTheSuggestedLevel() {
        let apps = AppAccessCatalog.make(
            settings: JarvisSettings(),
            knownApps: [AppInfo(bundleId: "net.whatsapp.WhatsApp", name: "WhatsApp")], tools: []
        )
        #expect(apps.first { $0.bundleId == "net.whatsapp.WhatsApp" }?.trust == .stepByStep)
    }
}
