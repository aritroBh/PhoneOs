import Foundation
import JarvisCore
import Observation

/// Restoring a file, step by step, as the sheet shows it: the file, its passphrase, what it
/// would change with the owner's choice, what was done. Nothing on the phone changes before
/// `restore()`.
@MainActor
@Observable
public final class BackupRestore: Identifiable {
    public enum Step: Sendable, Equatable {
        /// The file is read and checked.
        case opening
        /// It is encrypted.
        case passphrase
        case preview(BackupPreview)
        case done(BackupResult)
        /// Nothing more can be done with it here; why, in the owner's words.
        case ended(String)
    }

    public private(set) var step = Step.opening
    /// How many previews there have been: more than one when the phone changed meanwhile.
    public private(set) var previews = 0
    /// Why the last touch did not do what it says, in the owner's words.
    public private(set) var problem: String?
    /// The passphrase is being tried, which takes a moment on purpose.
    public private(set) var isUnlocking = false
    /// What of the file the owner takes.
    public var choice = BackupChoice()

    @ObservationIgnored private let service: BackupService
    @ObservationIgnored private let changed: @MainActor () -> Void
    /// The file while it waits for its passphrase.
    @ObservationIgnored private var locked: Data?
    @ObservationIgnored private var opened: OpenedBackup?
    /// iOS's page is up.
    @ObservationIgnored private var isAsking = false

    /// `changed`: a restore has replaced Jarvis's files; whoever shows what was in them reads
    /// them again.
    public init(service: BackupService, changed: @escaping @MainActor () -> Void) {
        self.service = service
        self.changed = changed
    }

    /// The file's bytes, or why there are none.
    public func open(_ file: Result<Data, BackupProblem>) async {
        guard step == .opening else { return }
        do {
            let data = try file.get()
            if try BackupService.needsPassphrase(data) {
                locked = data
                step = .passphrase
            } else {
                try await show(data, passphrase: nil)
            }
        } catch {
            step = .ended(error.message)
        }
    }

    public func unlock(_ passphrase: String) async {
        guard step == .passphrase, !isUnlocking, let locked else { return }
        isUnlocking = true
        problem = nil
        defer { isUnlocking = false }
        do {
            try await show(locked, passphrase: passphrase)
            self.locked = nil
        } catch .file(let error) where error != .WrongPassphrase {
            self.locked = nil
            step = .ended(BackupProblem.file(error).message)
        } catch {
            problem = error.message
        }
    }

    private func show(_ data: Data, passphrase: String?) async throws(BackupProblem) {
        let backup = try await service.open(data, passphrase: passphrase)
        let preview = try service.preview(backup)
        opened = backup
        previews += 1
        step = .preview(preview)
    }

    /// Restores what `choice` takes, after iOS's check of the owner when that lets Jarvis do
    /// more. When the phone has changed since the preview was made, nothing happens and there is
    /// a new one: what lets Jarvis do more has to be switched on again there.
    public func restore() async {
        guard case .preview(let preview) = step, let backup = opened, !isAsking else { return }
        problem = nil
        let choice = choice
        isAsking = true
        let isOwner = await service.isOwner(taking: choice, from: preview)
        isAsking = false
        guard isOwner else {
            problem = BackupProblem.notOwner.message
            return
        }
        do {
            let result = try service.restore(backup, shown: preview, choice: choice)
            opened = nil
            step = .done(result)
            changed()
        } catch .outdated(let now) {
            self.choice.loosened = []
            self.choice.routines = false
            previews += 1
            step = .preview(now)
            problem = BackupProblem.outdated(now).message
        } catch .unfinished {
            opened = nil
            step = .ended(BackupProblem.unfinished.message)
            changed()
        } catch {
            problem = error.message
        }
    }
}
