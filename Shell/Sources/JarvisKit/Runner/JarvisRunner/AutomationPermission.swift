import Foundation
import Synchronization

/// Whether iOS still lets the runner see the screen and tap.
///
/// iOS can take that away from a runner that goes on running: when the owner holds both volume
/// buttons, and, as other projects report, after a lock or some hours (docs/JARVIS-RUNNER.md,
/// 4b). The process lives, its port answers, and questions that need no screen are still
/// answered. A tap then fails in silence: XCTest records an issue and returns as after any other
/// tap. Only a new start of the runner is known to bring the permission back.
///
/// XCTest says it in a sentence, in the error of a failed snapshot and in the issues it records.
/// That text can quote the screen, so it is compared here and neither kept nor passed on.
public final class AutomationPermission: Sendable {
    /// Goes to the client in place of XCTest's own error.
    public struct Missing: Error, Equatable, Sendable, CustomStringConvertible {
        public init() {}
        public var description: String {
            "iOS has ended the runner's permission to see the screen and tap; close \(RunnerReadiness.appName) in the app switcher and open it again"
        }
    }

    /// What XCTest says when the permission was taken away (`XCTDaemonErrorDomain`, code 41), and
    /// when nobody entered the passcode at the start.
    private static let sentences = [
        "Not authorized for performing UI testing actions",
        "Timed out while enabling automation mode",
    ]

    /// Nobody works with the runner when it was not used for this long. During a task Jarvis
    /// looks, acts or reads the lock state at least every 3 s (`DriverConfiguration`).
    static let taskPause: Duration = .seconds(10)

    private struct State {
        var missing = false
        var issues = 0
        var workedMs: UInt64?
        var changed: @Sendable () -> Void = {}
    }

    private let state = Mutex(State())
    private let clock: @Sendable () -> UInt64

    public init(clock: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs) {
        self.clock = clock
    }

    public var isMissing: Bool { state.withLock { $0.missing } }

    /// How many issues were heard. One more after a touch than before it says that something was
    /// wrong with the touch: XCTest itself returns as after any other.
    public var issues: Int { state.withLock { $0.issues } }

    /// `then` is called after every change, on whatever thread it happened.
    public func onChange(_ then: @escaping @Sendable () -> Void) { state.withLock { $0.changed = then } }

    /// Makes `look`, which reaches for a screen and throws when that fails. Its success shows
    /// that the permission is there. An error that says it is gone becomes `Missing`; any other
    /// is thrown as it is and says nothing about the permission.
    public func checking<T>(_ look: () throws -> T) throws -> T {
        do {
            let seen = try look()
            set(missing: false)
            return seen
        } catch {
            guard Self.says(String(describing: error)) else { throw error }
            set(missing: true)
            throw Missing()
        }
    }

    /// An issue XCTest recorded, in its own words.
    public func heard(_ issue: String) {
        state.withLock { $0.issues += 1 }
        if Self.says(issue) { set(missing: true) }
    }

    /// Somebody looks, acts or reads the lock state: whether the permission is there shows by
    /// itself.
    public func working() {
        let now = clock()
        state.withLock { $0.workedMs = now }
    }

    /// Before the runner answers that it works. During a task that is known already, and a look
    /// of its own would cost every tap a tree. Outside one Jarvis asks because it wants to know,
    /// and nothing else would notice: then `look` is made.
    public func prove(by look: () throws -> Void) throws {
        let now = clock()
        let (missing, workedMs) = state.withLock { ($0.missing, $0.workedMs) }
        if let workedMs, now &- min(now, workedMs) < Self.taskPause.wholeMilliseconds {
            if missing { throw Missing() }
            return
        }
        try checking(look)
    }

    private static func says(_ text: String) -> Bool {
        sentences.contains { text.range(of: $0, options: .caseInsensitive) != nil }
    }

    private func set(missing now: Bool) {
        let changed = state.withLock { s -> (@Sendable () -> Void)? in
            defer { s.missing = now }
            return s.missing == now ? nil : s.changed
        }
        changed?()
    }
}
