import Foundation
import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

/// Launch arguments of `BackupUITests` and the screen gallery (with `-jarvis-playground` only).
enum BackupQA {
    private static let arguments = Set(ProcessInfo.processInfo.arguments)
    /// `-jarvis-open-backup`: another app hands over `ExampleBackup` at launch.
    static let opensOne = arguments.isSuperset(of: ["-jarvis-playground", "-jarvis-open-backup"])
    /// `-jarvis-open-damaged-backup`: the same file with one bit changed.
    static let opensADamagedOne = arguments.isSuperset(of: ["-jarvis-playground", "-jarvis-open-damaged-backup"])
}

/// A backup made just now, where the share sheet takes it from.
struct MadeBackup: Equatable {
    var file: URL
    var bytes: Int
    /// It has no passphrase.
    var isOpen: Bool
}

/// Making and restoring backups. The rules are in JarvisKit (`BackupService`, `BackupRestore`),
/// the screens are `BackupView` and `RestoreSheet`.
extension AppModel {
    /// At the end of `init`.
    func startBackups() {
        // The copy for the share sheet that an earlier launch left behind.
        BackupFile.removeShared()
        RunLogFile.removeShared()
        if BackupQA.opensOne || BackupQA.opensADamagedOne { Task { await openExampleBackup() } }
    }

    func makeBackup(_ protection: BackupProtection, pastTasks: Bool) async throws(BackupProblem) -> MadeBackup {
        let data = try await backups.make(protection: protection, pastTasks: pastTasks)
        let file = try BackupFile.share(data, name: BackupFile.name(for: Date()))
        return MadeBackup(file: file, bytes: data.count, isOpen: protection == .none)
    }

    // MARK: - Restoring

    /// Starts with a file the owner picked in Files. Nothing changes before their last touch
    /// on the sheet.
    func restoring(_ picked: Result<URL, any Error>) -> BackupRestore {
        let restore = BackupRestore(service: backups) { [weak self] in self?.backupRestored() }
        Task { await restore.open(await Self.read(picked)) }
        return restore
    }

    /// "Open in Jarvis": a file another app handed over. The result of an ended run makes room
    /// for it; a run that goes on stays, and the sheet comes after it (`OpenedBackupScene`).
    func openBackup(_ file: URL) {
        if awayPhase != .off { exitAway() }
        skillChoice = nil
        setupPage = nil
        if showingRun { dismissRun() }
        if showingWorkflowRun { dismissWorkflowRun() }
        openedBackup = restoring(.success(file))
    }

    /// The bytes of a file somebody hands over, or why there are none. Not on the main actor: a
    /// file in iCloud Drive may have to be fetched first.
    private nonisolated static func read(_ picked: Result<URL, any Error>) async -> Result<Data, BackupProblem> {
        do {
            let file = try picked.get()
            // Outside Jarvis's own folder a file may be read between these two calls only.
            let mayRead = file.startAccessingSecurityScopedResource()
            defer { if mayRead { file.stopAccessingSecurityScopedResource() } }
            defer { BackupFile.removeHandedOver(file) }
            guard !BackupFile.isTooLarge(file) else { return .failure(.file(.TooLarge)) }
            try await bringOntoPhone(file)
            return .success(try BackupFile.read(file))
        } catch let problem as BackupProblem {
            return .failure(problem)
        } catch {
            return .failure(.storage("The file could not be opened (\(error.localizedDescription))."))
        }
    }

    /// A restore has replaced Jarvis's files. (The skills and the workflows were read again
    /// with it.)
    private func backupRestored() {
        settingsReplaced()
        refreshSkills()
        refreshWorkflows()
        Task { await refresh() }
    }

    // MARK: - QA

    /// What iOS does when another app hands a file over: a copy in Jarvis's inbox, and its URL.
    private func openExampleBackup() async {
        do {
            var data = try await ExampleBackup.make()
            if BackupQA.opensADamagedOne { data[data.count / 2] ^= 1 }
            let inbox = FileManager.default.temporaryDirectory.appendingPathComponent("QA-Inbox", isDirectory: true)
            try FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
            let file = inbox.appendingPathComponent(BackupFile.name(for: Date()))
            try data.write(to: file)
            opened(url: file)
        } catch {
            // A test that waits for the sheet would not say why it never comes.
            fatalError("the example backup could not be made: \(error)")
        }
    }
}

// MARK: - Showing the sheet

/// Shows the restore sheet for `waiting` as soon as this view can: `active` says whether it is
/// not covered.
struct RestorePresenter: ViewModifier {
    @EnvironmentObject private var model: AppModel
    @Binding var waiting: BackupRestore?
    var active = true
    /// For a view at the bottom, how many covers there are below it: the sheet then waits until a
    /// form that is open has been left. iOS would take that away, with what was typed into it
    /// (`RunCover`).
    var above: Int?
    @State private var shown: BackupRestore?

    func body(content: Content) -> some View {
        content
            .sheet(item: $shown) { restore in
                RestoreSheet(restore: restore)
                    .runBehindSheet()
                    .environmentObject(model)
                    .preferredColorScheme(.dark)
            }
            .task(id: active ? waiting?.id : nil) {
                guard active, waiting != nil else { return }
                await Self.nothingMoves()
                // (Its own sheet only changes its content.)
                while let above, shown == nil, !Task.isCancelled, Presented.count > above {
                    try? await Task.sleep(for: .milliseconds(250))
                }
                guard !Task.isCancelled, let next = waiting else { return }
                waiting = nil
                shown = next
            }
    }

    /// Waits until what was over the view (the file picker, a run's result) has left: a sheet
    /// cannot start while another presentation is still on its way out. At most 3 s; it takes
    /// about half a second.
    private static func nothingMoves() async {
        for _ in 0..<30 {
            // Also before the first look: the leaving begins with the next update of the views.
            try? await Task.sleep(for: .milliseconds(100))
            if Task.isCancelled || !somethingMoves { return }
        }
    }

    private static var somethingMoves: Bool {
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows {
                var top = window.rootViewController
                while let controller = top {
                    if controller.isBeingDismissed || controller.isBeingPresented { return true }
                    top = controller.presentedViewController
                }
            }
        }
        return false
    }
}

/// Shows the restore sheet for a file another app handed over. Applied to the tabs and to the
/// first run; only one of them is active at a time (nothing can be presented from under a
/// full-screen cover).
struct OpenedBackupScene: ViewModifier {
    @EnvironmentObject private var model: AppModel
    /// How many covers there are below the view.
    var above: Int
    var active: Bool

    func body(content: Content) -> some View {
        content.modifier(RestorePresenter(waiting: $model.openedBackup, active: active, above: above))
    }
}
