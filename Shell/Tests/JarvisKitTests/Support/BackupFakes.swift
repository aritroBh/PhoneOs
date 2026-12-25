import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// Numbers from a fixed seed: a test that fails makes the same content again.
struct SeededNumbers: RandomNumberGenerator {
    private var state: UInt64
    init(_ seed: UInt64) { state = seed &* 0x9E37_79B9_7F4A_7C15 | 1 }

    mutating func next() -> UInt64 {
        state ^= state << 13
        state ^= state >> 7
        state ^= state << 17
        return state
    }

    /// Words in several scripts, with emoji and quotes: nothing a name may not hold.
    mutating func text(_ most: Int = 40) -> String {
        let words = ["garden", "Licht", "свет", "照明", "🌻", "Zoë's", "\"quoted\"", "مصباح", "naïve", "a,b", "[x]"]
        let line = (0...Int.random(in: 0...4, using: &self)).map { _ in words.randomElement(using: &self)! }.joined(separator: " ")
        return String(line.prefix(most))
    }
}

/// Fresh "random" bytes per call, the same in every run.
final class SeededBytes: RandomSource {
    private let numbers: Mutex<SeededNumbers>
    init(_ seed: UInt64) { numbers = Mutex(SeededNumbers(seed)) }
    func bytes(count: Int) throws -> Data {
        numbers.withLock { n in Data((0..<count).map { _ in UInt8.random(in: 0...255, using: &n) }) }
    }
}

/// One installation of Jarvis: its folder, its stores and its backup service. A second one over
/// the same folder is the next launch.
@MainActor
final class BackupPhone {
    nonisolated static let passphrase = "four plain words here"
    /// The clock of everything here, so two phones that do the same hold the same bytes.
    nonisolated static let now = Date(timeIntervalSince1970: 1_800_000_000)

    let dir: URL
    let files: FaultyFiles
    let coordinator: JarvisCoordinator
    let gate: SettingsGate
    let skills: SkillLibrary
    let workflows: WorkflowLibrary
    var busy = false
    /// Without a passcode, until a test gives it one.
    let owner = FakeOwner()
    private(set) lazy var service = BackupService(
        coordinator: coordinator, settings: gate, skills: skills, workflows: workflows, owner: OwnerCheck(port: owner), random: SeededBytes(7),
        appVersion: "0.1.0", isBusy: { [unowned self] in busy }, now: { Self.now }
    )

    var paths: JarvisPaths { coordinator.paths }

    init(over dir: URL? = nil, files: FaultyFiles = FaultyFiles()) {
        self.dir = dir ?? scratchDirectory("backup")
        self.files = files
        let paths = JarvisPaths(directory: self.dir)
        // As `AppModel.init`.
        paths.removeLeftovers()
        gate = SettingsGate(store: SettingsStore(fileURL: paths.settings, files: files))
        coordinator = JarvisCoordinator(
            paths: paths, selection: .live, agentBundleIds: [], tools: nil, configuration: DriverConfiguration(), demoDelay: .zero,
            demoLockedPolls: 0, maxLockedWaitOverrideMs: nil, viewerFrames: ViewerFrameStore(), approvalFrames: ApprovalFrameStore(),
            demoRunner: nil, files: files
        )
        skills = SkillLibrary(fileURL: paths.skills, files: files, now: { Self.now })
        workflows = WorkflowLibrary(fileURL: paths.workflows, skills: skills, files: files, now: { Self.now })
    }

    func cleanUp() { try? FileManager.default.removeItem(at: dir) }

    /// Puts something into every store, also what is never in a backup.
    func fill(_ seed: UInt64) throws {
        var n = SeededNumbers(seed)
        for i in 0..<Int.random(in: 1...6, using: &n) {
            let trigger = "say \(n.text().filter { !"{}".contains($0) }) \(i)"
            try skills.save(SkillDraft(name: "\(n.text(30)) \(seed)-\(i)", summary: n.text(), triggers: [trigger],
                                       instructions: "\(n.text(200))\n\(n.text(200))", apps: ["com.apple.mobilenotes"],
                                       confineToApps: Bool.random(using: &n), enabled: Bool.random(using: &n)))
            try workflows.save(WorkflowDraft(
                name: "\(n.text(30)) \(seed)-\(i)", enabled: Bool.random(using: &n),
                trigger: TriggerDraft(kind: TriggerDraft.Kind.allCases.randomElement(using: &n)!, phrase: trigger, hour: 7, minute: 30, key: "home"),
                steps: [StepDraft(kind: .runTask, text: n.text(100)), StepDraft(kind: .notify, text: n.text(100))]
            ))
        }
        try write(Self.memory(routines: Int.random(in: 1...5, using: &n), seed: seed), to: paths.memory)
        for i in 0..<Int.random(in: 1...8, using: &n) {
            try coordinator.ledger.store.append(Self.record("\(seed)-\(i)", task: n.text(80), at: 1_700_000_000 + Double(i) * 60 + Double(seed)))
        }
        var rules = JarvisSettings()
        rules.maxSteps = Int.random(in: 5...200, using: &n)
        rules.setAsksBefore(.systemSetting, Bool.random(using: &n))
        rules.appTrust.append(AppTrust(bundleIdPrefix: "com.example.garden", name: "Garden", level: .trusted))
        rules.remoteControlEnabled = true
        rules.modelBaseURL = "http://192.168.1.20:8080"
        rules.awayAcknowledged = true
        try gate.save(rules)
    }

    func write(_ text: String, to url: URL) throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }

    static func record(_ id: String, task: String, at seconds: Double, summary: String = "Done") -> TaskRecord {
        TaskRecord(id: id, task: task, status: .success, summary: summary, steps: 3, modelCalls: 2, durationMs: 4_000,
                   apps: ["com.apple.Preferences"], finishedAt: Date(timeIntervalSince1970: seconds))
    }

    /// A memory as the core saves it: routines, and everything else it keeps.
    static func memory(routines: Int, seed: UInt64) -> String {
        let flows = (0..<routines).map { i in
            """
            {"id":"x","app_bundle_id":"com.apple.Preferences","intent_key":"open page \(seed) \(i)","steps":[\
            {"fingerprint":7,"role":"button","called":"Page","app_bundle_id":"com.apple.Preferences","action":{"type":"tap"},"screen_hash_before":5,"place":"app:com.apple.Preferences"}],\
            "successes":4,"failures":1,"last_used_ms":\(i),"retired":false}
            """
        }
        return """
        {"schema_version":1,"flows":{"flows":[\(flows.joined(separator: ","))]},"profile":{"fields":{"email":{"value":"owner@example.com","sensitive":false}}},\
        "log":{"entries":[{"task":"text Ana","outcome":"success"}]},"approved_apps":["com.apple.MobileSMS"]}
        """
    }

    /// The core's stores as they are on the disk.
    var stores: BackupStores {
        get throws {
            BackupStores(skillsJson: try skills.snapshotJSON(), workflowsJson: try workflows.snapshotJSON(), memoryJson: text(paths.memory))
        }
    }

    func text(_ url: URL) -> String { (try? String(contentsOf: url, encoding: .utf8)) ?? "" }

    /// Everything Jarvis keeps, as the files have it.
    var everything: [String: String] {
        Dictionary(uniqueKeysWithValues: [paths.settings, paths.skills, paths.workflows, paths.memory, paths.history].map { ($0.lastPathComponent, text($0)) })
    }

    var history: [TaskRecord] { coordinator.ledger.store.load() }

    /// A backup of this phone. Without a passphrase unless the test is about one: a key costs a
    /// quarter of a second of processor time on purpose, and other suites run beside these.
    func backup(pastTasks: Bool = true, protection: BackupProtection = .none) async throws -> Data {
        try await service.make(protection: protection, pastTasks: pastTasks)
    }

    /// Opens `data` here and restores what `choice` makes of the preview.
    @discardableResult
    func restore(_ data: Data, _ choose: (BackupPreview) -> BackupChoice = { _ in .everything }) async throws -> BackupResult {
        let opened = try await service.open(data, passphrase: Self.passphrase)
        let preview = try service.preview(opened)
        return try service.restore(opened, shown: preview, choice: choose(preview))
    }
}

extension BackupChoice {
    /// All that needs no switch of its own, and the learned routines.
    static var everything: BackupChoice {
        var choice = BackupChoice()
        choice.routines = true
        return choice
    }

    /// The same with every loosened setting switched on.
    static func all(of preview: BackupPreview) -> BackupChoice {
        var choice = everything
        choice.loosened = Set((preview.settings ?? []).filter(\.loosens).map(\.id))
        return choice
    }
}
