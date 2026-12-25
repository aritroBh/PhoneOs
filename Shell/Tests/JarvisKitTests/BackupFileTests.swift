import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// Backup files of every format and part version there ever was. They stay as they were
/// written: people have such files.
private let writtenFiles = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("core/jarvis-backup/tests/files")

@MainActor
@Suite("Backup: files of every version stay readable", .timeLimit(.minutes(1)), .serialized)
struct BackupVersionTests {
    /// The phone the files were made on.
    private func writer() throws -> BackupPhone {
        let phone = BackupPhone()
        try phone.skills.save(SkillDraft(name: "Water the garden 🌻", summary: "Both beds", triggers: ["water the {bed}"],
                                         instructions: "Open Garden.\nWater it twice.", apps: ["com.example.garden"], confineToApps: true))
        try phone.workflows.save(WorkflowDraft(
            name: "Morgens", trigger: TriggerDraft(kind: .schedule, days: [.mon, .fri], hour: 7, minute: 30),
            steps: [StepDraft(kind: .runSkill, skillId: "water-the-garden", args: ["bed": "roses"]), StepDraft(kind: .notify, text: "Watered")]
        ))
        try phone.write(BackupPhone.memory(routines: 1, seed: 1), to: phone.paths.memory)
        try phone.coordinator.ledger.store.append(BackupPhone.record("0B6FA1C2-0000-4000-8000-000000000001", task: "water the roses", at: 1_766_600_000))
        var rules = JarvisSettings()
        rules.policyMode = .stepByStep
        rules.maxSteps = 25
        rules.denyCategories = [.payment]
        rules.appTrust.append(AppTrust(bundleIdPrefix: "com.example.garden", name: "Garden", level: .trusted))
        try phone.gate.save(rules)
        return phone
    }

    @Test("version 1, with a passphrase and without", arguments: ["v1.jarvisbackup", "v1-open.jarvisbackup"])
    func version1(name: String) async throws {
        let url = writtenFiles.appendingPathComponent(name)
        // Once per version, with its first build: JARVIS_WRITE_BACKUP_FILES=1 swift test --filter BackupVersionTests
        if ProcessInfo.processInfo.environment["JARVIS_WRITE_BACKUP_FILES"] == "1", !FileManager.default.fileExists(atPath: url.path) {
            let phone = try writer()
            defer { phone.cleanUp() }
            try await phone.backup(protection: name == "v1.jarvisbackup" ? .passphrase(BackupPhone.passphrase) : .none).write(to: url)
        }
        let data = try Data(contentsOf: url)
        #expect(try BackupService.needsPassphrase(data) == (name == "v1.jarvisbackup"))
        let phone = BackupPhone()
        defer { phone.cleanUp() }
        let opened = try await phone.service.open(data, passphrase: BackupPhone.passphrase)
        let preview = try phone.service.preview(opened)
        #expect(preview.madeAt == BackupPhone.now && preview.appVersion == "0.1.0" && preview.notes.isEmpty)
        #expect(preview.settings?.map(\.id) == ["policy_mode", "never.payment", "max_steps", "app_trust.com.example.garden"])
        #expect(preview.settings?.filter(\.loosens).map(\.title) == ["Garden (com.example.garden)"])
        #expect(preview.routines.map(\.words) == ["open page 1 0"])
        // The file has the button's whole label ("Wi-Fi"), and this expected it. A label is a
        // screen's text, which a routine does not keep any more: only the owner's own words of it
        // stay, and "open page 1 0" holds none of this one.
        #expect(preview.routines.first?.steps
            == ["Tap a button whose name is not kept (in com.apple.Preferences)", "Let the model look whether it is done"])
        #expect(preview.skills.map(\.wasOn) == [true] && preview.workflows.map(\.wasOn) == [true])

        _ = try phone.service.restore(opened, shown: preview, choice: .all(of: preview))
        let skill = try #require(phone.skills.skill(id: "water-the-garden"))
        #expect(skill.name == "Water the garden 🌻" && skill.triggers == ["water the {bed}"] && skill.confineToApps && !skill.enabled)
        #expect(skill.instructions == "Open Garden.\nWater it twice." && skill.params.map(\.name) == ["bed"])
        let workflow = try #require(phone.workflows.workflow(id: "morgens"))
        #expect(workflow.trigger == .schedule(schedule: Schedule(days: [.mon, .fri], hour: 7, minute: 30)) && workflow.steps.count == 2)
        #expect(phone.history.map(\.task) == ["water the roses"])
        #expect(phone.gate.settings.policyMode == .stepByStep && phone.gate.settings.trust(for: "com.example.garden") == .trusted)
    }
}

@Suite("Backup: the file on the phone", .timeLimit(.minutes(1)))
struct BackupFileTests {
    @Test("the name is the date in plain digits, in the phone's own time zone")
    func name() throws {
        let newYear = Date(timeIntervalSince1970: 1_798_761_600) // 2027-01-01 00:00 UTC
        #expect(BackupFile.name(for: newYear, timeZone: try #require(TimeZone(identifier: "UTC"))) == "Jarvis 2027-01-01.jarvisbackup")
        #expect(BackupFile.name(for: newYear, timeZone: try #require(TimeZone(identifier: "America/New_York"))) == "Jarvis 2026-12-31.jarvisbackup")
    }

    @Test("every file Jarvis keeps is either in a backup or stays out for a reason")
    func everyFileIsDecided() throws {
        let travels: Set = ["settings", "history", "memory", "skills", "workflows"]
        let staysOut = [
            "demoMemory": "the demo phone's, nothing of the owner",
            "models": "gigabytes that can be fetched again",
            "workflowSchedule": "which times already fired on this phone",
            "running": "runs of this phone that have not ended",
            "alarms": "alarms iOS holds on this phone",
            "remoteAudit": "what other devices did with this phone",
            "runLog": "names what stood on the screens of other apps",
            "waitingRequests": "what the owner wants done next here, not on the next phone",
        ]
        let shell = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let source = try String(contentsOf: shell.appendingPathComponent("Sources/JarvisKit/App/JarvisCoordinator.swift"), encoding: .utf8)
        let start = try #require(source.range(of: "public struct JarvisPaths"))
        let end = try #require(source[start.upperBound...].range(of: "\n}\n"))
        let kept = Set(source[start.upperBound..<end.lowerBound].matches(of: /public var (\w+): URL \{/).map { String($0.1) })
        #expect(kept.contains("settings"), "JarvisPaths is written another way: this test reads nothing")
        let undecided = kept.subtracting(travels).subtracting(staysOut.keys).sorted()
        #expect(undecided.isEmpty, """
        New files: \(undecided). If they hold what the owner made, they go into a backup (docs/ARCHITECTURE.md, "Backup"); \
        if not, name them here with the reason.
        """)
        #expect(travels.union(staysOut.keys).isSubset(of: kept), "a name that is no file")
    }

    @Test("iOS is told of the same type and ending, and opens such files in Jarvis")
    func declared() throws {
        let shell = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let lines = try String(contentsOf: shell.appendingPathComponent("project.yml"), encoding: .utf8)
            .split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.hasPrefix("#") }
        let declaration = try #require(lines.firstIndex(of: "UTExportedTypeDeclarations:"))
        let documents = try #require(lines.firstIndex(of: "CFBundleDocumentTypes:"))
        #expect(declaration < documents)
        #expect(lines[declaration..<documents].contains("- UTTypeIdentifier: \(BackupFile.typeIdentifier)"))
        #expect(lines[declaration..<documents].contains("- \(BackupFile.fileExtension)"))
        #expect(lines[documents...].prefix(5).contains("- \(BackupFile.typeIdentifier)"))
        #expect(lines.contains("LSSupportsOpeningDocumentsInPlace: true"))
    }

    @Test("a file is read up to the limit and not further")
    func reading() throws {
        let dir = scratchDirectory("backup-file")
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent("../\(dir.lastPathComponent)/a b.jarvisbackup")
        let most = Int(backupMaxFileBytes())
        try Data("hello".utf8).write(to: url)
        #expect(try BackupFile.read(url) == Data("hello".utf8))
        try Data(count: most).write(to: url)
        #expect(try BackupFile.read(url).count == most)
        // A sparse file of 40 GB: nothing of it but the first bytes is read.
        let handle = try FileHandle(forWritingTo: url)
        try handle.truncate(atOffset: 40_000_000_000)
        try handle.close()
        #expect(throws: BackupProblem.file(.TooLarge)) { try BackupFile.read(url) }
        #expect(throws: BackupProblem.self) { try BackupFile.read(dir.appendingPathComponent("none")) }
        #expect(throws: BackupProblem.self) { try BackupFile.read(dir) }
    }

    @Test("a file that is too long is known by its length alone")
    func length() throws {
        let dir = scratchDirectory("backup-length")
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent("a.jarvisbackup")
        for (length, tooLarge) in [(0, false), (UInt64(backupMaxFileBytes()), false), (UInt64(backupMaxFileBytes()) + 1, true)] {
            try Data().write(to: url)
            let handle = try FileHandle(forWritingTo: url)
            try handle.truncate(atOffset: length)
            try handle.close()
            #expect(BackupFile.isTooLarge(URL(fileURLWithPath: url.path)) == tooLarge, "\(length)")
        }
        #expect(!BackupFile.isTooLarge(dir.appendingPathComponent("none")))
    }

    @Test("of a file another app handed over only iOS's copy in Jarvis's own inbox is removed")
    func inbox() throws {
        let home = scratchDirectory("backup-home"), elsewhere = scratchDirectory("backup-else")
        defer { for dir in [home, elsewhere] { try? FileManager.default.removeItem(at: dir) } }
        func file(_ path: String, in dir: URL) throws -> URL {
            let url = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data("x".utf8).write(to: url)
            return url
        }
        func isThere(_ url: URL) -> Bool { FileManager.default.fileExists(atPath: url.path) }
        let copies = [try file("Documents/Inbox/a.jarvisbackup", in: home), try file("tmp/dev.jarvis-Inbox/a b.jarvisbackup", in: home)]
        let others = [try file("Documents/a.jarvisbackup", in: home), try file("Inbox/a.jarvisbackup", in: elsewhere),
                      try file("Documents/Inbox/deeper/a.jarvisbackup", in: home)]
        // A link in the inbox does not stand for what it points to.
        let link = home.appendingPathComponent("Documents/Inbox/link.jarvisbackup")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: others[0])
        for url in copies + others + [link] { BackupFile.removeHandedOver(url, home: home) }
        #expect(!copies.contains(where: isThere) && others.allSatisfy(isThere))
        BackupFile.removeHandedOver(home.appendingPathComponent("Documents/../../\(elsewhere.lastPathComponent)/Inbox/a.jarvisbackup"), home: home)
        #expect(others.allSatisfy(isThere))
    }

    @Test("the copy for the share sheet is one file, and goes")
    func sharing() throws {
        let dir = scratchDirectory("backup-share")
        defer { try? FileManager.default.removeItem(at: dir) }
        let first = try BackupFile.share(Data("one".utf8), name: "Jarvis 2027-01-01.jarvisbackup", in: dir)
        let second = try BackupFile.share(Data("two".utf8), name: "Jarvis 2027-01-02.jarvisbackup", in: dir)
        #expect(!FileManager.default.fileExists(atPath: first.path))
        #expect(try Data(contentsOf: second) == Data("two".utf8) && second.lastPathComponent == "Jarvis 2027-01-02.jarvisbackup")
        BackupFile.removeShared(in: dir)
        #expect(!FileManager.default.fileExists(atPath: second.path))
        BackupFile.removeShared(in: dir)
    }
}

@Suite("Backup: the form for a new one", .timeLimit(.minutes(1)))
struct BackupFormTests {
    @Test("a file is made only with a good passphrase typed twice, or after the warning")
    func form() {
        var form = BackupForm()
        #expect(form.protection == nil && form.problem != nil && !form.pastTasks)
        for (first, second) in [("", ""), ("short", "short"), ("1234567890", "1234567890"), ("aaaaaaaaaaaaa", "aaaaaaaaaaaaa"),
                                ("four plain words", ""), ("four plain words", "four plain word")] {
            form.passphrase = first
            form.again = second
            #expect(form.protection == nil && form.problem != nil, "\(first)")
        }
        form.passphrase = "four plain words"
        form.again = "four plain words "
        #expect(form.protection == .passphrase("four plain words") && form.problem == nil)
        form.acceptOpenFile()
        #expect(form.protection == BackupProtection.none && form.isOpen)
        #expect(form.passphrase.isEmpty && form.again.isEmpty)
        // Going back asks for a passphrase again.
        form.usePassphrase()
        #expect(form.protection == nil && !form.isOpen)
    }

    @Test("every problem has words for the owner, and none of them is the program's")
    func messages() {
        let kinds: [BackupPartKind] = [.settings, .skills, .workflows, .routines, .history]
        let errors: [BackupFileError] = [.NotABackup, .TooLarge, .CutShort, .Damaged, .Newer, .PassphraseNeeded, .WrongPassphrase, .Malformed,
                                         .WeakPassphrase(problem: .tooShort), .Entropy, .Internal]
            + kinds.map { .PartTooLarge(kind: $0) } + kinds.map { .Phone(kind: $0) }
        let problems: [BackupProblem] = errors.map { .file($0) } + [.busy, .storage("The disk is full."), .unfinished]
        for problem in problems {
            let text = problem.message
            #expect(text.hasSuffix(".") && text.count > 15 && !text.contains("(") && !text.contains("_"), "\(text)")
        }
    }

    @Test("text from a file is one line without hidden characters")
    func oneLine() {
        #expect(BackupText.oneLine("  a\u{202E}b\n\n\tc\u{200B}  ", most: 10) == "ab c")
        #expect(BackupText.oneLine("🌻 Zoë", most: 10) == "🌻 Zoë")
        #expect(BackupText.oneLine(String(repeating: "é", count: 50), most: 10) == String(repeating: "é", count: 9) + "…")
        #expect(BackupText.oneLine("\u{FEFF}\u{2060}", most: 10) == "")
        #expect(BackupText.date(milliseconds: 0) == nil && BackupText.date(milliseconds: .max) == nil)
        #expect(BackupText.date(milliseconds: 1_800_000_000_000) != nil)
    }
}
