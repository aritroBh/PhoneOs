import Foundation
import JarvisCore

/// How a new backup is protected.
public enum BackupProtection: Sendable, Equatable {
    /// Encrypted with this passphrase.
    case passphrase(String)
    /// Readable and changeable for anyone who has the file. Only after the owner was told so
    /// (`BackupForm`).
    case none
}

/// What a backup made now would hold.
public struct BackupContents: Sendable, Equatable {
    public var skills: Int
    public var workflows: Int
    public var routines: Int
    public var pastTasks: Int
    /// Things of the owner's that are not in the file, with the reason, one line each.
    public var leftOut: [String]
}

/// An opened backup file. Everything in it was read and checked; nothing on the phone changed.
public struct OpenedBackup: Sendable {
    let file: JarvisBackup
    let info: BackupInfo
    let settings: BackupSettings?
    let history: BackupHistory?
}

/// What restoring a file would do, for the owner to read first. It is compared with a fresh one
/// when they agree to it, so nothing else happens than what they read.
public struct BackupPreview: Sendable, Equatable {
    /// When the file says it was made, and by which version. Whoever makes a file can write
    /// anything here.
    public var madeAt: Date?
    public var appVersion: String
    /// The settings that would change (`nil`: the file has none this build can use).
    public var settings: [SettingsChange]?
    public var skills: [BackupSkillLine]
    public var workflows: [BackupWorkflowLine]
    public var routines: [BackupRoutineLine]
    /// Past tasks that would be added.
    public var pastTasks: Int
    /// Past tasks in the file, those the phone has already and those without room included.
    public var pastTasksInFile: Int
    /// What of the file is not used, and what of it takes the place of something this phone
    /// cannot read, one line each.
    public var notes: [String]

    /// Whether restoring could change anything on this phone.
    public var changesSomething: Bool {
        var all = BackupChoice()
        all.routines = true
        all.loosened = Set((settings ?? []).map(\.id))
        return changesSomething(all)
    }

    /// Whether restoring what `choice` takes changes anything on this phone.
    public func changesSomething(_ choice: BackupChoice) -> Bool {
        (settings ?? []).contains(where: choice.takes)
            || choice.skills && skills.contains { $0.fate == .added }
            || choice.workflows && workflows.contains { $0.fate == .added }
            || choice.routines && routines.contains { $0.fate == .added }
            || choice.pastTasks && pastTasks > 0
    }
}

/// What the owner takes over from a file. The defaults are what happens when they change
/// nothing: whatever would let Jarvis do more than now is off.
public struct BackupChoice: Sendable, Equatable {
    /// The settings that make Jarvis more careful or change neither way.
    public var settings = true
    /// The settings that loosen something (`SettingsChange.id`), each switched on by itself.
    public var loosened: Set<String> = []
    public var skills = true
    public var workflows = true
    /// Learned routines start by the owner's words, so they wait for the owner's switch.
    public var routines = false
    public var pastTasks = true

    public init() {}

    /// Whether `change` happens.
    func takes(_ change: SettingsChange) -> Bool {
        change.loosens ? loosened.contains(change.id) : settings
    }

    /// The settings it takes from `preview` that let Jarvis do more.
    func looser(in preview: BackupPreview) -> Set<String> {
        Set((preview.settings ?? []).filter { $0.loosens && takes($0) }.map(\.id))
    }
}

/// What a restore did.
public struct BackupResult: Sendable, Equatable {
    /// A skill or a workflow that was added, switched off.
    public struct Arrived: Sendable, Equatable {
        public let id: String
        /// The file says that it was switched on.
        public let wasOn: Bool
    }

    public var settings = 0
    public var skills: [Arrived] = []
    public var workflows: [Arrived] = []
    public var routines = 0
    public var pastTasks = 0
}

/// Why a backup was not made, opened or restored.
public enum BackupProblem: Error, Sendable, Equatable {
    /// The file or the passphrase (the core's reason).
    case file(BackupFileError)
    /// A task or a workflow runs: it would write what it learned over a restored memory.
    case busy
    /// Jarvis's own files cannot be read now, or a save failed. Nothing changed.
    case storage(String)
    /// The phone changed since the preview was made: here is the new one. Nothing changed.
    case outdated(BackupPreview)
    /// The restore counts and could not be finished: the next launch finishes it.
    case unfinished
    /// iOS did not confirm that it is the owner who makes a backup, or lets Jarvis do more with
    /// one. Nothing changed.
    case notOwner

    /// In the owner's words.
    public var message: String { BackupText.message(self) }
}

/// Makes a backup of this phone's stores, says what a file would change, and restores one.
///
/// A restore writes the settings, skills, workflows, memory and history as one change
/// (`FileSwap`), under the locks of all of them, and only while nothing runs. Nothing in a file
/// is used as a path, an address or a command.
///
/// Making a file, and taking settings from one that let Jarvis do more, takes the owner
/// (`OwnerCheck`).
@MainActor
public final class BackupService {
    private let paths: JarvisPaths
    private let memoryURL: URL
    private let files: any FileLayer
    private let historyStore: TaskHistoryStore
    private let ledger: TaskLedger
    private let settings: SettingsGate
    private let skills: SkillLibrary
    private let workflows: WorkflowLibrary
    private let owner: OwnerCheck
    private let random: any RandomSource
    private let appVersion: String
    private let isBusy: @MainActor () -> Bool
    private let now: @Sendable () -> Date

    /// `isBusy`: whether a task or a workflow runs (`TaskCenter.isBusy`).
    public init(coordinator: JarvisCoordinator, settings: SettingsGate, skills: SkillLibrary, workflows: WorkflowLibrary,
                owner: OwnerCheck, random: any RandomSource, appVersion: String, isBusy: @escaping @MainActor () -> Bool,
                now: @escaping @Sendable () -> Date = Date.init) {
        self.paths = coordinator.paths
        self.memoryURL = coordinator.memoryURL
        self.files = coordinator.files
        self.ledger = coordinator.ledger
        self.historyStore = coordinator.ledger.store
        self.settings = settings
        self.skills = skills
        self.workflows = workflows
        self.owner = owner
        self.random = random
        self.appVersion = appVersion
        self.isBusy = isBusy
        self.now = now
    }

    // MARK: - Making one

    /// What a backup made now would hold.
    public func contents() throws(BackupProblem) -> BackupContents {
        try problems {
            let summary = try backupSummary(stores: try stores())
            return BackupContents(skills: Int(summary.skills), workflows: Int(summary.workflows), routines: Int(summary.routines),
                                  pastTasks: min(try pastTasks().count, BackupHistory.maxRecords),
                                  leftOut: summary.leftOut.map(BackupText.leftOut))
        }
    }

    /// Makes a backup and returns the file's bytes. An encrypted one takes a moment, off the
    /// main thread.
    public func make(protection: BackupProtection, pastTasks includesPastTasks: Bool) async throws(BackupProblem) -> Data {
        guard await owner.passes(.backup, about: ["backup"]) else { throw .notOwner }
        let current = try problems { try stores() }
        let rules = try problems { try BackupSettings(settings.settings).json() }
        let history = try problems { includesPastTasks ? try BackupHistory.json(try pastTasks()) : nil }
        let entropy = try problems { try random.bytes(count: 32) }
        let passphrase: String? = switch protection {
        case .passphrase(let text): BackupForm.normalized(text)
        case .none: nil
        }
        let version = appVersion
        let nowMs = Self.milliseconds(now())
        let made = await Task.detached(priority: .userInitiated) {
            Result {
                try makeBackup(stores: current, settingsJson: rules, historyJson: history, appVersion: version, nowMs: nowMs,
                               passphrase: passphrase, entropy: entropy)
            }
        }.value
        return try problems { try made.get() }
    }

    // MARK: - Opening one

    /// Whether `data` is a backup that needs its passphrase. Throws what is wrong with it when
    /// it is not a whole backup.
    public nonisolated static func needsPassphrase(_ data: Data) throws(BackupProblem) -> Bool {
        do { return try backupNeedsPassphrase(file: data) } catch { throw problem(error) }
    }

    /// Reads and checks a file, off the main thread. Nothing on the phone changes.
    public func open(_ data: Data, passphrase: String?) async throws(BackupProblem) -> OpenedBackup {
        let passphrase = passphrase.map(BackupForm.normalized)
        let now = now()
        let opened = await Task.detached(priority: .userInitiated) {
            Result {
                let file = try JarvisBackup.open(file: data, passphrase: passphrase)
                let info = file.info()
                return OpenedBackup(file: file, info: info, settings: info.settingsJson.flatMap(BackupSettings.init(json:)),
                                    history: info.historyJson.flatMap { BackupHistory(json: $0, now: now) })
            }
        }.value
        return try problems { try opened.get() }
    }

    /// What restoring `backup` would do now.
    public func preview(_ backup: OpenedBackup) throws(BackupProblem) -> BackupPreview {
        try problems { try preview(backup, stores: try stores(), pastTasks: try pastTasks()) }
    }

    private func preview(_ backup: OpenedBackup, stores: BackupStores, pastTasks: [TaskRecord]) throws -> BackupPreview {
        let plan = try backup.file.plan(stores: stores, nowMs: Self.milliseconds(now()))
        return BackupPreview(
            madeAt: BackupText.date(milliseconds: backup.info.madeMs), appVersion: backup.info.appVersion,
            settings: backup.settings?.changes(on: settings.settings),
            skills: plan.skills, workflows: plan.workflows, routines: plan.routines,
            pastTasks: backup.history?.merged(into: pastTasks, capacity: historyStore.capacity).added ?? 0,
            pastTasksInFile: backup.history?.records.count ?? 0,
            notes: BackupText.notes(backup) + BackupText.replaced(plan)
        )
    }

    // MARK: - Restoring one

    /// Lets iOS make sure that it is the owner when `choice` takes something from `shown` that
    /// lets Jarvis do more. `restore` throws `.notOwner` without it.
    public func isOwner(taking choice: BackupChoice, from shown: BackupPreview) async -> Bool {
        await owner.passes(.restore, about: choice.looser(in: shown))
    }

    /// Restores what `choice` takes from `backup`: all of it or, when anything stops it,
    /// nothing. `shown` is the preview the owner agreed to. Synchronous on the main actor, so no
    /// task can start in the middle.
    public func restore(_ backup: OpenedBackup, shown: BackupPreview, choice: BackupChoice) throws(BackupProblem) -> BackupResult {
        guard owner.isFree(choice.looser(in: shown)) else { throw .notOwner }
        guard !isBusy() else { throw .busy }
        try problems { try rulesAreSaved() }
        // Finished tasks that are not in the history file yet go there first.
        _ = ledger.records()
        defer { settings.reload() }
        return try problems {
            // A memory save an earlier run left behind (a slow disk) lands before this, not after.
            try FileMemoryStore.queue(for: memoryURL).sync {
                try workflows.whileReplaced { workflowsJSON in
                    try skills.whileReplaced { skillsJSON in
                        try StoredFile.exclusively(paths.settings) {
                            try StoredFile.exclusively(paths.history) {
                                let stores = BackupStores(skillsJson: skillsJSON, workflowsJson: workflowsJSON,
                                                          memoryJson: try readMemory())
                                return try replace(with: backup, stores: stores, shown: shown, choice: choice)
                            }
                        }
                    }
                }
            }
        }
    }

    /// Under every lock: checks the preview once more, puts the new files together and swaps
    /// them in.
    private func replace(with backup: OpenedBackup, stores: BackupStores, shown: BackupPreview, choice: BackupChoice) throws -> BackupResult {
        let current = try pastTasks()
        let preview = try preview(backup, stores: stores, pastTasks: current)
        guard preview == shown else { throw BackupProblem.outdated(preview) }

        var result = BackupResult()
        var contents: [String: Data] = [:]
        func put(_ url: URL, _ json: String) { contents[url.lastPathComponent] = Data(json.utf8) }

        let changes = (preview.settings ?? []).filter(choice.takes)
        if !changes.isEmpty {
            var rules = settings.settings
            for change in changes { change.apply(to: &rules) }
            contents[paths.settings.lastPathComponent] = try SettingsStore.encoded(rules)
            result.settings = changes.count
        }
        let merged = try backup.file.merge(
            stores: stores, take: BackupTake(skills: choice.skills, workflows: choice.workflows, routines: choice.routines),
            nowMs: Self.milliseconds(now())
        )
        if let json = merged.skillsJson {
            put(paths.skills, json)
            result.skills = preview.skills.filter { $0.fate == .added }.map { .init(id: $0.skill.id, wasOn: $0.wasOn) }
        }
        if let json = merged.workflowsJson {
            put(paths.workflows, json)
            result.workflows = preview.workflows.filter { $0.fate == .added }.map { .init(id: $0.workflow.id, wasOn: $0.wasOn) }
        }
        if let json = merged.memoryJson {
            put(memoryURL, json)
            result.routines = preview.routines.filter { $0.fate == .added }.count
        }
        if choice.pastTasks, preview.pastTasks > 0, let history = backup.history {
            let merged = history.merged(into: current, capacity: historyStore.capacity)
            contents[paths.history.lastPathComponent] = try TaskHistoryStore.encoded(merged.records)
            result.pastTasks = merged.added
        }
        if !contents.isEmpty { try FileSwap.replace(contents, in: paths, files: files) }
        return result
    }

    // MARK: - The phone's stores

    /// The core's stores as they are now. Throws when one cannot be read: a backup of a phone
    /// Jarvis cannot read would be an empty one that looks like a good one.
    private func stores() throws -> BackupStores {
        try rulesAreSaved()
        guard !skills.isWriteBlocked, !workflows.isWriteBlocked else { throw BackupProblem.storage(BackupText.unreadable) }
        let memory = try FileMemoryStore.queue(for: memoryURL).sync { try readMemory() }
        return BackupStores(skillsJson: try skills.snapshotJSON(), workflowsJson: try workflows.snapshotJSON(), memoryJson: memory)
    }

    /// Throws while the rules cannot be read, or while the owner's last change of them is not on
    /// the disk: a backup would hold other rules than the screen shows, and a restore would drop
    /// the change without a word.
    private func rulesAreSaved() throws {
        if let why = settings.refusal ?? settings.unsavedMessage { throw BackupProblem.storage(why) }
    }

    /// The memory's bytes, on its queue. A damaged one is left to the next run, which sets it
    /// aside.
    private func readMemory() throws -> String {
        switch StoredFile.readData(memoryURL, files: files) {
        case .loaded(let data): return String(decoding: data, as: UTF8.self)
        case .missing: return ""
        case .unreadable, .damaged: throw BackupProblem.storage(BackupText.unreadable)
        }
    }

    private func pastTasks() throws -> [TaskRecord] {
        let read = historyStore.read()
        guard read.mayWrite else { throw BackupProblem.storage(BackupText.unreadable) }
        return read.value(or: [])
    }

    private static func milliseconds(_ date: Date) -> UInt64 {
        UInt64(max(0, (date.timeIntervalSince1970 * 1_000).rounded()))
    }

    // MARK: - Problems

    private func problems<T>(_ body: () throws -> T) throws(BackupProblem) -> T {
        do { return try body() } catch { throw Self.problem(error) }
    }

    private nonisolated static func problem(_ error: any Error) -> BackupProblem {
        switch error {
        case let problem as BackupProblem: problem
        case let error as BackupFileError: .file(error)
        case is FileSwap.Unfinished: .unfinished
        case let error as SkillLibraryError: .storage(error.description)
        case let error as WorkflowLibraryError: .storage(error.description)
        default: .storage(StoredFile.describe(error))
        }
    }
}
