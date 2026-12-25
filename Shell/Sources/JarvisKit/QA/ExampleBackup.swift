import Foundation
import JarvisCore

/// A backup as another phone would have made it, for the screen gallery and the UI tests:
/// `ExampleData`, two learned routines, and rules that differ from a new phone's both ways.
public enum ExampleBackup {
    public static let passphrase = "four plain words"

    @MainActor
    public static func make() async throws -> Data {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-example-backup-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let paths = JarvisPaths(directory: folder)
        try ExampleData.write(to: paths)
        try Data(memory.utf8).write(to: paths.memory)
        let settings = SettingsGate(store: SettingsStore(fileURL: paths.settings))
        try settings.save(rules)
        let skills = SkillLibrary(fileURL: paths.skills)
        let service = BackupService(
            coordinator: JarvisCoordinator(paths: paths, selection: .live, agentBundleIds: []), settings: settings, skills: skills,
            workflows: WorkflowLibrary(fileURL: paths.workflows, skills: skills), owner: OwnerCheck(port: PhoneWithoutPasscode()),
            random: GeneratorRandomSource(), appVersion: "0.1.0", isBusy: { false }
        )
        return try await service.make(protection: .passphrase(passphrase), pastTasks: true)
    }

    static var rules: JarvisSettings {
        var rules = JarvisSettings()
        rules.denyCategories = [.payment, .purchase]
        rules.maxMinutes = 5
        rules.relaxedCategories = [.systemSetting]
        rules.liveViewScreenshots = true
        rules.appTrust.append(AppTrust(bundleIdPrefix: "com.example.garden", name: "Garden", level: .trusted))
        return rules
    }

    /// The memory with the two routines, as the core saves it.
    static let memory = #"""
    {"schema_version":1,"flows":{"flows":[
    {"id":"a","app_bundle_id":"com.apple.Preferences","intent_key":"turn on dark mode","steps":[
    {"fingerprint":1,"role":"button","app_bundle_id":"com.apple.Preferences","action":{"type":"tap"},"screen_hash_before":1},
    {"fingerprint":2,"role":"button","called":"Dark","app_bundle_id":"com.apple.Preferences","action":{"type":"tap"},"screen_hash_before":2}],
    "successes":5,"failures":0,"last_used_ms":1,"retired":false},
    {"id":"b","app_bundle_id":"com.apple.mobiletimer","intent_key":"start the stopwatch","steps":[
    {"fingerprint":3,"role":"button","called":"Start","app_bundle_id":"com.apple.mobiletimer","action":{"type":"tap"},"screen_hash_before":3}],
    "successes":3,"failures":0,"last_used_ms":1,"retired":false}
    ]},"profile":{"fields":{}},"log":{"entries":[]},"approved_apps":[]}
    """#
}
