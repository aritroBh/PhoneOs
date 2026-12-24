import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("A disk that is full, or fails, while a task runs", .timeLimit(.minutes(1)))
@MainActor
struct FullDiskTests {
    private func run(_ files: FaultyFiles, _ name: String) async throws -> (AppHarness, Outcome) {
        let h = AppHarness(name, rules: ScriptedOwner.Rules(approve: [.firstUse]), files: files)
        guard case .success(let task) = h.center.start("Turn off Wi-Fi") else { throw InjectedError(message: "refused") }
        return (h, try await value(of: task, name).outcome)
    }

    @Test("from any file call on: the task runs to its end, the owner sees it and is told when it was not saved; with room again it is saved, once",
          arguments: [FaultyFiles.Fault.full, .ioError])
    func fromAnyCallOn(fault: FaultyFiles.Fault) async throws {
        let (whole, _) = try await run(FaultyFiles(), "disk-count")
        defer { whole.cleanUp() }
        let calls = whole.files.calls.count
        #expect(calls > 8)

        for from in 0..<calls {
            let at = "\(fault) from call \(from) on (\(whole.files.calls[from]))"
            let files = FaultyFiles { n, _ in n >= from ? fault : nil }
            let (h, outcome): (AppHarness, Outcome)
            do {
                (h, outcome) = try await run(files, "disk-\(from)")
            }
            defer { h.cleanUp() }
            // Reading what Jarvis learned is the one thing a run cannot do without: it would
            // save over what it could not read.
            if outcome.status == .failed {
                #expect(fault == .ioError && outcome.summary == JarvisCoordinator.memoryUnreadable, "\(at): \(outcome.summary)")
                #expect(!h.center.isBusy)
                continue
            }
            #expect(outcome.status == .success, "\(at): \(outcome.summary)")
            // The task is in Activity now, saved or not.
            #expect(h.history(true).map(\.status) == [.success], "\(at): \(h.history(true))")
            for problem in h.coordinator.storageProblems {
                #expect(problem.count < 300 && !notForTheOwner.contains { problem.contains($0) }, "\(at): \(problem)")
            }

            // Closed while the disk is still bad: the next launch knows of the task as far as
            // there was room to write, and never twice.
            let closed = AppHarness("disk-closed", relaunchOf: h)
            #expect(closed.history(true).count <= 1, "\(at)")
            // Either everything was on the disk before it failed, or the owner was told.
            let saved = closed.history(true).map(\.status) == [.success]
            #expect(saved || !h.coordinator.storageProblems.isEmpty, "\(at): nobody is told that something was not saved")

            // Room again: everything is saved without a further task.
            files.setFault { _, _ in nil }
            #expect(h.history(true).count == 1)
            #expect(h.coordinator.ledger.problem == nil, "\(at): \(h.coordinator.ledger.problem ?? "")")
            let next = AppHarness("disk-next", relaunchOf: h)
            #expect(next.history(true).count == 1, "\(at): \(next.history(true))")
            #expect(!names(in: h.dir).contains { $0.contains("corrupt") }, "\(at): a good file was set aside")
        }
    }

    @Test("one call that fails is made good by the next: nothing is lost and nothing is said")
    func oneCall() async throws {
        let (whole, _) = try await run(FaultyFiles(), "disk-count-one")
        defer { whole.cleanUp() }
        for at in 0..<whole.files.calls.count {
            for fault in [FaultyFiles.Fault.full, .ioError] {
                let (h, outcome) = try await run(FaultyFiles(fault, at: at), "disk-one-\(at)")
                defer { h.cleanUp() }
                if outcome.status == .failed { #expect(outcome.summary == JarvisCoordinator.memoryUnreadable); continue }
                #expect(h.history(true).map(\.status) == [.success], "\(fault) at \(whole.files.calls[at])")
                #expect(h.coordinator.ledger.problem == nil)
                #expect(AppHarness("disk-one-next", relaunchOf: h).history(true).count == 1, "\(fault) at \(whole.files.calls[at])")
            }
        }
    }
}

@Suite("What the owner reads when a save fails", .timeLimit(.minutes(1)))
struct SaveFailureSentenceTests {
    /// How the systems put it: the call's own error, and Foundation's around it (its dump holds
    /// the domain, the code, the user info and the file's whole path).
    private static let errors: [(name: String, error: NSError, says: String)] = {
        let path = "/var/mobile/Containers/Data/Application/8F0C/skills.json"
        func posix(_ code: Int32) -> NSError { NSError(domain: NSPOSIXErrorDomain, code: Int(code)) }
        func cocoa(_ code: CocoaError.Code, _ inner: Int32) -> NSError {
            NSError(domain: NSCocoaErrorDomain, code: code.rawValue, userInfo: [
                NSFilePathErrorKey: path, NSUnderlyingErrorKey: posix(inner),
                NSLocalizedDescriptionKey: "You can\u{2019}t save the file \u{201C}skills.json\u{201D}.",
            ])
        }
        return [
            ("no space, from the call", posix(ENOSPC), "No space left on this phone"),
            ("no space, from Foundation", cocoa(.fileWriteOutOfSpace, ENOSPC), "No space left on this phone"),
            ("no space, only underneath", cocoa(.fileWriteUnknown, ENOSPC), "No space left on this phone"),
            ("over the quota", posix(EDQUOT), "No space left on this phone"),
            ("not allowed", cocoa(.fileWriteNoPermission, EACCES), "You can\u{2019}t save the file"),
        ]
    }()

    @Test("settings, skills, workflows and what was learned: why, in one line, and no dump")
    @MainActor func sentences() async throws {
        for (name, error, says) in Self.errors {
            let dir = scratchDirectory("save-sentence")
            defer { try? FileManager.default.removeItem(at: dir) }
            let files = RefusingFiles(error: error)
            let skills = SkillLibrary(fileURL: dir.appendingPathComponent("skills.json"), files: files)
            let workflows = WorkflowLibrary(fileURL: dir.appendingPathComponent("workflows.json"), skills: skills, files: files)
            var said: [String] = []
            do { _ = try skills.save(SkillDraft(name: "One", triggers: ["one"])) } catch { said.append(OwnerText.problem(error)) }
            do { _ = try workflows.save(WorkflowDraft(name: "One", steps: [StepDraft(kind: .notify, text: "Hello")])) } catch { said.append(OwnerText.problem(error)) }
            do { try SettingsStore(fileURL: dir.appendingPathComponent("settings.json"), files: files).save(JarvisSettings()) } catch {
                said.append(SettingsGate.unsavedMessage(error))
            }
            do { try await FileMemoryStore(fileURL: dir.appendingPathComponent("memory.json"), files: files).save("{}") } catch {
                said.append(String(describing: error))
            }
            #expect(said.count == 4, "\(name): a save that failed did not say so")
            for text in said {
                #expect(text.contains(says), "\(name): \(text)")
                #expect(text.count < 200 && !(notForTheOwner + ["/var/mobile", dir.path]).contains { text.contains($0) }, "\(name): \(text)")
            }
        }
    }

    @Test("an error of Jarvis's own keeps its words")
    @MainActor func ownWords() {
        let own = StoredFileError.unreadable(file: "settings.json", reason: "locked")
        #expect(StoredFile.describe(own) == own.description)
        #expect(SettingsGate.unsavedMessage(own).contains("Try again once the phone has been unlocked."))
    }
}

/// Files that can be read and never written: every write throws `error`.
private struct RefusingFiles: FileLayer {
    let error: NSError
    private let disk = DiskFiles()

    init(error: NSError) { self.error = error }

    func read(_ url: URL) throws -> Data { try disk.read(url) }
    func exists(_ url: URL) -> Bool { disk.exists(url) }
    func names(in directory: URL) throws -> [String] { try disk.names(in: directory) }
    func createDirectory(_ directory: URL) throws { try disk.createDirectory(directory) }
    func write(_ data: Data, to url: URL) throws { throw error }
    func sync(_ url: URL) throws { try disk.sync(url) }
    func rename(_ url: URL, to target: URL) throws { try disk.rename(url, to: target) }
    func remove(_ url: URL) throws { try disk.remove(url) }
}

extension AppHarness {
    /// What Activity shows: the file and what could not be saved yet.
    func history(_ withUnsaved: Bool) -> [TaskRecord] { withUnsaved ? coordinator.ledger.records() : history }
}

private func names(in directory: URL) -> [String] { (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? [] }
