import Foundation
import JarvisCore
import Synchronization
@testable import JarvisKit

/// The demo phone, staged by a test: it locks and unlocks when told, shows words of the
/// test's choice on its screen, and keeps looks or commands waiting until told to go on.
final class StagedPhone: PhoneRunner, Sendable {
    private struct State {
        var locked = false
        var words: String?
        var looks: Latch?
        var commands: Latch?
    }

    private let inner = DemoPhone()
    private let state = Mutex(State())
    /// The bundle id of the app in front.
    private let app: String
    /// A notification on the lock screen.
    private let notice: String?

    init(words: String? = nil, app: String = DemoPhone.bundleId, notice: String? = nil) {
        self.app = app
        self.notice = notice
        state.withLock { $0.words = words }
    }

    /// The screen locks (its content is the lock screen's from here on) or unlocks.
    func setLocked(_ locked: Bool) { state.withLock { $0.locked = locked } }

    /// Every look (or command) from now on waits for the latch.
    func holdLooks(_ latch: Latch) { state.withLock { $0.looks = latch } }
    func holdCommands(_ latch: Latch) { state.withLock { $0.commands = latch } }

    func lockState() async throws -> DeviceLockState { state.withLock { $0.locked } ? .locked : .unlocked }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        await state.withLock { $0.looks }?.hang()
        let (locked, words) = state.withLock { ($0.locked, $0.words) }
        let size = DemoPhone.screenSize
        if locked {
            var lockScreen = DemoPhone.node(.application, "SpringBoard", Rect(x: 0, y: 0, width: size.width, height: size.height))
            if let notice { lockScreen.children.append(DemoPhone.node(.staticText, notice, Rect(x: 16, y: 500, width: 361, height: 60))) }
            return RunnerObservation(root: lockScreen, appBundleId: "com.apple.springboard", screenSize: size, deviceLocked: true)
        }
        var tree = DemoPhone.tree(for: inner.page)
        if let words {
            tree.children.append(DemoPhone.node(.staticText, words, Rect(x: 16, y: 700, width: 361, height: 20)))
        }
        return RunnerObservation(root: tree, appBundleId: app, appName: DemoPhone.appName, screenSize: size,
                                 lockState: .unlocked)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        await state.withLock { $0.commands }?.hang()
        if state.withLock({ $0.locked }) { return .deviceLocked() }
        return try await inner.perform(command)
    }
}

/// Hands out phones in turn: one per run, the last one again for every later run.
final class PhonesInTurn: Sendable {
    private let left: Mutex<[StagedPhone]>
    init(_ phones: [StagedPhone]) { left = Mutex(phones) }
    func next() -> StagedPhone { left.withLock { $0.count > 1 ? $0.removeFirst() : $0[0] } }
}
