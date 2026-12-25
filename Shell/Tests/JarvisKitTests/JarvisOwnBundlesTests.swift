import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// Twenty-fifth review: Jarvis's own bundles are an exact list, and the core matches it
/// exactly. Since every installation has its own bundle id, the list is worked out from facts
/// of the running package (`JarvisBundleFacts`), in the app and in the runner by the same code.
@Suite("Jarvis's own bundles", .timeLimit(.minutes(1)))
struct JarvisOwnBundlesTests {
    private static let team = "A1B2C3D4E5"

    private func facts(_ running: String, built: String = "org.example.helper", team: String? = Self.team) -> JarvisBundleFacts {
        JarvisBundleFacts(running: running, built: built, team: team)
    }

    // MARK: - The list the core gets

    @Test("the list is the main id and its own runner apps; empty main gives none")
    func ids() {
        #expect(JarvisOwnBundles.ids(main: "dev.jarvis.app") == [
            "dev.jarvis.app", "dev.jarvis.app.runner.xctrunner", "dev.jarvis.app.uitests.xctrunner",
        ])
        #expect(JarvisOwnBundles.ids(main: "").isEmpty)
    }

    @Test("installed from Xcode under the owner's own id: the ids it was built with")
    func asBuilt() {
        #expect(JarvisOwnBundles.ids(facts("org.example.helper")) == [
            "org.example.helper", "org.example.helper.runner.xctrunner", "org.example.helper.uitests.xctrunner",
        ])
        // The simulator's packages carry no profile.
        #expect(JarvisOwnBundles.ids(facts("org.example.helper", team: nil)).count == 3)
    }

    @Test("signed by a tool that adds the team: the same ending on every id, after `.xctrunner`")
    func teamAdded() {
        #expect(JarvisOwnBundles.ids(facts("org.example.helper.A1B2C3D4E5")) == [
            "org.example.helper.A1B2C3D4E5",
            "org.example.helper.runner.xctrunner.A1B2C3D4E5",
            "org.example.helper.uitests.xctrunner.A1B2C3D4E5",
        ])
    }

    @Test("an id that is neither gives the running id alone: the runner's is not guessed", arguments: [
        // Typed into the tool by hand.
        ("com.somebody.renamed", "A1B2C3D4E5"),
        // Looks like an added team, but it is not the team that signed the package.
        ("org.example.helper.Z9Z9Z9Z9Z9", "A1B2C3D4E5"),
        ("org.example.helper.A1B2C3D4E5", nil),
        // Only starts or ends like Jarvis's id.
        ("org.example.helper.evil", "A1B2C3D4E5"),
        ("org.example.helper.A1B2C3D4E5.evil", "A1B2C3D4E5"),
        ("org.example.helperA1B2C3D4E5", "A1B2C3D4E5"),
        ("ORG.example.helper", "A1B2C3D4E5"),
        // The runner's id is not the app's.
        ("org.example.helper.runner.xctrunner", "A1B2C3D4E5"),
    ] as [(String, String?)])
    func unknown(running: String, team: String?) {
        let f = facts(running, team: team)
        #expect(JarvisBundleIds(f, runningAs: .app) == nil)
        #expect(JarvisOwnBundles.ids(f) == [running])
    }

    @Test("without a built id, or with one that was not filled in, nothing is worked out")
    func noBuiltId() {
        for built in ["", "$(JARVIS_BUNDLE_ID)"] {
            #expect(JarvisBundleIds(facts("org.example.helper", built: built), runningAs: .app) == nil)
            #expect(JarvisBundleIds(facts("org.example.helper.runner.xctrunner", built: built), runningAs: .runner) == nil)
        }
        // An empty built id must not match an id that is only an ending.
        #expect(JarvisBundleIds(facts(".runner.xctrunner", built: ""), runningAs: .runner) == nil)
        #expect(JarvisOwnBundles.ids(facts("", built: "")).isEmpty)
    }

    // MARK: - The runner's side

    @Test("the runner and the app work out the same ids, from their own facts, for both ways of signing")
    func bothSidesAgree() throws {
        for added in ["", "." + Self.team] {
            let app = try #require(JarvisBundleIds(facts("org.example.helper" + added), runningAs: .app))
            let runner = try #require(JarvisBundleIds(facts("org.example.helper.runner.xctrunner" + added), runningAs: .runner))
            let tests = try #require(JarvisBundleIds(facts("org.example.helper.uitests.xctrunner" + added), runningAs: .uiTests))
            #expect(app == runner)
            #expect(app == tests)
            #expect(runner.app == "org.example.helper" + added)
        }
    }

    /// The runner hands its key to the app it launches, so it launches the one exact app or none.
    @Test("a runner under any other id names no app at all", arguments: [
        "org.example.helper", "org.example.helper.runner", "org.example.helper.runner.xctrunner.Z9Z9Z9Z9Z9",
        "org.example.helper.A1B2C3D4E5.runner.xctrunner", "org.example.helper.uitests.xctrunner", "com.somebody.renamed", "",
    ])
    func runnerUnknown(running: String) {
        #expect(JarvisBundleIds(facts(running), runningAs: .runner) == nil)
    }

    // MARK: - The facts

    /// A provisioning profile is a signed message around a property list: bytes, the list as
    /// plain XML, bytes.
    private func profile(_ teams: String) -> Data {
        var data = Data([0x30, 0x82, 0x2F, 0x01, 0x06, 0x09, 0x00, 0xFF])
        data.append(Data("""
        <?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
        <plist version="1.0">
        <dict>
        	<key>ApplicationIdentifierPrefix</key>
        	<array><string>OTHERPREFX</string></array>
        	<key>Entitlements</key>
        	<dict><key>application-identifier</key><string>A1B2C3D4E5.org.example.helper</string></dict>
        	<key>TeamIdentifier</key>
        	\(teams)
        </dict>
        </plist>
        """.utf8))
        data.append(Data([0xA0, 0x82, 0x0D, 0x3C, 0x00, 0x31]))
        return data
    }

    @Test("the team is read from the profile inside the package; anything unclear gives none")
    func team() {
        #expect(ProvisioningProfile.team(in: profile("<array><string>A1B2C3D4E5</string></array>")) == "A1B2C3D4E5")
        #expect(ProvisioningProfile.team(in: profile("<array></array>")) == nil)
        #expect(ProvisioningProfile.team(in: profile("<array><string>A1B2C3D4E5</string><string>Z9Z9Z9Z9Z9</string></array>")) == nil)
        #expect(ProvisioningProfile.team(in: profile("<string>A1B2C3D4E5</string>")) == nil)
        for bad in ["", "A1B2C3D4E", "A1B2C3D4E5F", "a1b2c3d4e5", "A1B2.3D4E5", "A1B2C3D4É"] {
            #expect(ProvisioningProfile.team(in: profile("<array><string>\(bad)</string></array>")) == nil, "\(bad)")
        }
        #expect(ProvisioningProfile.team(in: Data()) == nil)
        #expect(ProvisioningProfile.team(in: Data("</plist><?xml".utf8)) == nil)
        #expect(ProvisioningProfile.team(in: Data("<?xml version=\"1.0\"?><plist><dict>".utf8)) == nil)
    }

    @Test("the facts are read from the two bundles: running id and profile from the app, built id from the test bundle")
    func readFacts() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-bundles-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        func bundle(_ name: String, _ info: [String: String], profile: Data? = nil) throws -> Bundle {
            let url = dir.appendingPathComponent(name)
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            try PropertyListSerialization.data(fromPropertyList: info, format: .xml, options: 0)
                .write(to: url.appendingPathComponent("Info.plist"))
            if let profile { try profile.write(to: url.appendingPathComponent("embedded.mobileprovision")) }
            return try #require(Bundle(url: url))
        }
        let runnerApp = try bundle("Runner.app", ["CFBundleIdentifier": "org.example.helper.runner.xctrunner.A1B2C3D4E5"],
                                   profile: profile("<array><string>A1B2C3D4E5</string></array>"))
        let tests = try bundle("Runner.xctest", ["CFBundleIdentifier": "org.example.helper.runner",
                                                 JarvisBundleFacts.builtIdKey: "org.example.helper"])
        let read = JarvisBundleFacts(app: runnerApp, builtIdIn: tests)
        #expect(read == facts("org.example.helper.runner.xctrunner.A1B2C3D4E5"))
        #expect(JarvisBundleIds(read, runningAs: .runner)?.app == "org.example.helper.A1B2C3D4E5")
        // No key and no profile: nothing is made up.
        #expect(JarvisBundleFacts(app: tests, builtIdIn: runnerApp) == facts("org.example.helper.runner", built: "", team: nil))
    }

    // MARK: - The project

    private static let shell = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    private struct Target {
        var name: String
        var type = "", id = "", entitlements = ""
    }

    /// The targets of `project.yml` with their type, bundle id and entitlements file (a line
    /// reader: a target is a key with two spaces in front of it, under `targets:`).
    private func targets() throws -> [Target] {
        let text = try String(contentsOf: Self.shell.appendingPathComponent("project.yml"), encoding: .utf8)
        var found: [Target] = []
        var inTargets = false
        for line in text.split(separator: "\n", omittingEmptySubsequences: true) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("#") { continue }
            let indent = line.prefix { $0 == " " }.count
            if indent == 0 { inTargets = trimmed == "targets:"; continue }
            guard inTargets else { continue }
            if indent == 2, trimmed.hasSuffix(":") { found.append(Target(name: String(trimmed.dropLast()))); continue }
            guard !found.isEmpty else { continue }
            let parts = trimmed.split(separator: ":", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
            guard parts.count == 2 else { continue }
            if indent == 4, parts[0] == "type" { found[found.count - 1].type = parts[1] }
            if parts[0] == "PRODUCT_BUNDLE_IDENTIFIER" { found[found.count - 1].id = parts[1].trimmingCharacters(in: ["\""]) }
            if parts[0] == "CODE_SIGN_ENTITLEMENTS" { found[found.count - 1].entitlements = parts[1].trimmingCharacters(in: ["\""]) }
        }
        return found
    }

    /// Every target makes its id from the one setting, the app is the setting itself, and every
    /// UI-test target's app (`<id>.xctrunner`) is one of the ids worked out, with none left over.
    @Test("every target of project.yml makes its id from JARVIS_BUNDLE_ID, and the list matches them")
    func matchesProject() throws {
        let setting = "$(JARVIS_BUNDLE_ID)"
        let targets = try targets()
        #expect(targets.contains { $0.name == "Jarvis" && $0.type == "application" && $0.id == setting }, "\(targets)")
        for target in targets {
            #expect(target.id == setting || target.id.hasPrefix(setting + "."), "\(target.name): \(target.id)")
        }
        #expect(Set(targets.map(\.id)).count == targets.count, "two targets share an id: \(targets)")
        let testApps = targets.filter { $0.type == "bundle.ui-testing" }.map { $0.id + ".xctrunner" }
        #expect(!testApps.isEmpty)
        #expect(Set(testApps) == Set([setting + JarvisBundleIds.Part.runner.ending, setting + JarvisBundleIds.Part.uiTests.ending]))
    }

    /// `JARVIS_BUNDLE_ID` is given a value in one tracked place; the file with the owner's own
    /// is optional, read last (so it wins) and ignored by git; and every bundle that has to know
    /// the built id carries it. (A third setting since the app asks Apple for more memory: the
    /// install script replaces it for an Apple ID that is refused that. A fourth since Control,
    /// About says which commit the app was built from: `bootstrap.sh` writes it into a file that
    /// git ignores too, and it names no id.)
    @Test("the id and the team are set in Config/Jarvis.xcconfig alone")
    func oneSetting() throws {
        let config = try String(contentsOf: Self.shell.appendingPathComponent("Config/Jarvis.xcconfig"), encoding: .utf8)
        let lines = config.split(separator: "\n").map(String.init).filter { !$0.hasPrefix("//") }
        #expect(lines == ["JARVIS_BUNDLE_ID = dev.jarvis.app", "DEVELOPMENT_TEAM =", "JARVIS_ENTITLEMENTS = App/Jarvis/Jarvis.entitlements",
                          "JARVIS_COMMIT =", "#include? \"Build.xcconfig\"", "#include? \"Local.xcconfig\""])
        let ignored = try String(contentsOf: Self.shell.appendingPathComponent(".gitignore"), encoding: .utf8)
        #expect(Set(ignored.split(separator: "\n")).isSuperset(of: ["Config/Local.xcconfig", "Config/Build.xcconfig"]))
        let project = try String(contentsOf: Self.shell.appendingPathComponent("project.yml"), encoding: .utf8)
        let code = project.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.hasPrefix("#") }
        #expect(!code.contains { $0.contains("dev.jarvis") || $0.hasPrefix("DEVELOPMENT_TEAM") })
        #expect(code.filter { $0 == "\(JarvisBundleFacts.builtIdKey): $(JARVIS_BUNDLE_ID)" }.count == 3)
        #expect(code.filter { $0 == "Debug: Config/Jarvis.xcconfig" || $0 == "Release: Config/Jarvis.xcconfig" }.count == 2)
    }

    /// Xcode takes a target's entitlements from the file its setting names; the packages get
    /// theirs from App/TARGET/TARGET.entitlements (`scripts/device-build.sh`). One file, or an app
    /// installed the one way has rights that it lacks when installed the other.
    @Test("entitlements stand where both ways of signing look for them, and name no id")
    func entitlements() throws {
        let app = Self.shell.appendingPathComponent("App")
        let targets = try targets()
        for target in targets {
            let place = "App/\(target.name)/\(target.name).entitlements"
            let file = Self.shell.appendingPathComponent(place)
            let exists = FileManager.default.fileExists(atPath: file.path)
            #expect(target.entitlements == (exists ? (target.name == "Jarvis" ? "$(JARVIS_ENTITLEMENTS)" : place) : ""), "\(target.name)")
            if exists { #expect(try !String(contentsOf: file, encoding: .utf8).contains("dev.jarvis"), "\(place)") }
        }
        let files = try #require(FileManager.default.enumerator(at: app, includingPropertiesForKeys: nil))
        for case let file as URL in files where file.pathExtension == "entitlements" {
            let name = file.deletingPathExtension().lastPathComponent
            #expect(targets.contains { $0.name == name } && file.deletingLastPathComponent().lastPathComponent == name, "\(file.path)")
        }
    }

    /// XCTest makes the runner's first code by its Objective-C name. Under another name it makes
    /// nothing and says nothing, and the runner stays in front until XCTest ends it.
    @Test("the runner's first code is the class its Info.plist names")
    func principalClass() throws {
        let project = try String(contentsOf: Self.shell.appendingPathComponent("project.yml"), encoding: .utf8)
        let named = project.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { $0.hasPrefix("NSPrincipalClass:") }
        #expect(named == ["NSPrincipalClass: JarvisRunnerStart"])
        let code = try String(contentsOf: Self.shell.appendingPathComponent("App/JarvisRunner/JarvisRunnerStart.swift"), encoding: .utf8)
        #expect(code.contains("@objc(JarvisRunnerStart)\nfinal class JarvisRunnerStart: NSObject {"))
    }

    /// A runner that closes at once can say why only in the system's log. Since iOS 26 an iPhone
    /// shows "<private>" there for whatever `NSLog` writes; `Logger` shows text marked as public.
    @Test("nothing writes its log with NSLog, which an iPhone no longer shows")
    func readableLog() throws {
        for folder in ["App", "Sources/JarvisKit"] {
            let files = try #require(FileManager.default.enumerator(at: Self.shell.appendingPathComponent(folder), includingPropertiesForKeys: nil))
            for case let file as URL in files where file.pathExtension == "swift" {
                #expect(try !String(contentsOf: file, encoding: .utf8).contains("NSLog("), "\(file.lastPathComponent)")
            }
        }
    }

    /// No Swift file of the app, the runner or JarvisKit looks for the default id: under another id
    /// it would look for an app that is not there. (Comments may name it as an example.) One line
    /// names it now, to refuse it on an iPhone; before, none did.
    @Test("no source file names the default id, but for the line that refuses it")
    func noLiteral() throws {
        var named: [String] = []
        for folder in ["App", "Sources/JarvisKit"] {
            let root = Self.shell.appendingPathComponent(folder)
            let files = try #require(FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil))
            for case let file as URL in files where file.pathExtension == "swift" {
                let text = try String(contentsOf: file, encoding: .utf8)
                for line in text.split(separator: "\n") {
                    let code = line.trimmingCharacters(in: .whitespaces)
                    if code.hasPrefix("//") || !code.contains("dev.jarvis.app") { continue }
                    named.append("\(file.lastPathComponent): \(code)")
                }
            }
        }
        #expect(named == [#"JarvisBundleIds.swift: static let publicId = "dev.jarvis.app""#])
    }

    // MARK: - Through the core

    private func hidden(_ app: String, ids: [String]) throws -> Bool {
        let config = try SessionConfigBuilder.make(
            capabilities: ModelCapabilities(contextTokens: 8_000, supportsVision: false), agentBundleIds: ids
        )
        #expect(config.agentBundleIds == ids)
        let session = try JarvisSession(config: config, task: TaskSpec(id: "t", text: "x"), memoryJson: "")
        _ = session.step(nowMs: 1, event: .start)
        let root = UiNode(role: .application, label: "App", value: nil, identifier: nil, placeholder: nil,
                          frame: Rect(x: 0, y: 0, width: 393, height: 852), enabled: true, visible: true,
                          hittable: true, focused: false, selected: false, secure: false, children: [])
        let screen = Screen(appBundleId: app, appName: "App", size: Size(width: 393, height: 852), root: root,
                            keyboardVisible: false, orientation: .portrait)
        _ = session.step(nowMs: 2, event: .observed(observation: ScreenObservation(screen: screen, screenshot: nil,
                                                                                   deviceLocked: false)))
        return try session.progress().screenHidden
    }

    @Test("the builder passes the list through the FFI; the core matches it exactly")
    func throughFFI() throws {
        for own in [JarvisOwnBundles.ids(main: "dev.jarvis.app"), JarvisOwnBundles.ids(facts("org.example.helper.A1B2C3D4E5"))] {
            for id in own { #expect(try hidden(id, ids: own), "\(id)") }
            for id in [own[0] + ".evil", String(own[0].dropLast(4)), own[0].uppercased(), own[0] + ".runner"] {
                #expect(try !hidden(id, ids: own), "\(id)")
            }
        }
        #expect(try !hidden("dev.jarvis.app", ids: []))
    }
}
