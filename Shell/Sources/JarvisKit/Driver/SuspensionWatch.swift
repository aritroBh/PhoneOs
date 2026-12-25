import Foundation
import Synchronization

/// Notices that this process did not run for a while. iOS suspends an app in the background
/// that plays no sound, and nothing tells the app afterwards: its timers simply go on late,
/// and what it knew before looks fresh.
///
/// Whoever must not miss it calls `check()` every `beat` while it matters, and again right
/// before anything a stale reading would harm. More than `threshold` between two calls is a
/// time in which nothing ran.
public final class SuspensionWatch: Sendable {
    public struct Reading: Sendable, Equatable {
        /// Suspensions noticed since `start()`.
        public var count: Int
        /// Their length together, in milliseconds.
        public var totalMs: UInt64

        public init(count: Int = 0, totalMs: UInt64 = 0) {
            self.count = count
            self.totalMs = totalMs
        }
    }

    private struct State {
        var lastMs: UInt64
        var reading = Reading()
    }

    /// A gap longer than this counts.
    public static let threshold: Duration = .seconds(10)
    /// How often `check()` is called while it matters.
    public let beat: Duration
    private let thresholdMs: UInt64
    private let clock: any MonotonicClock
    private let state: Mutex<State>

    /// `clock` must go on while the process is suspended (`SystemMonotonicClock` does).
    ///
    /// `threshold`: ten beats in a row. How late a beat comes on a busy iPhone has not been
    /// measured, and a false alarm throws away what is going on, a reply of the model included.
    /// So the beats come from a `StrictTimer` and from the model's own work (`WorkBeat`), and the
    /// driver ends a run that gets nowhere (`SessionDriver`). A suspension shorter than this is no
    /// worse than a slow answer of the runner, which may take 20 s (`DriverConfiguration`), and
    /// meets the same checks (the core's age limit for a plan, the runner's look at the app in
    /// front).
    public init(clock: any MonotonicClock = SystemMonotonicClock(), beat: Duration = .seconds(1),
                threshold: Duration = SuspensionWatch.threshold) {
        self.clock = clock
        self.beat = beat
        self.thresholdMs = threshold.wholeMilliseconds
        self.state = Mutex(State(lastMs: clock.nowMs()))
    }

    /// Starts counting now: the time before was nobody's.
    public func start() {
        let now = clock.nowMs()
        state.withLock { $0 = State(lastMs: now) }
    }

    /// Says that the process runs, and what was noticed so far (a suspension that has just
    /// ended included).
    @discardableResult
    public func check() -> Reading {
        let now = clock.nowMs()
        return state.withLock { s in
            // A caller that read the clock before another one but gets here after it: nothing.
            let silent = now > s.lastMs ? now - s.lastMs : 0
            s.lastMs = max(s.lastMs, now)
            if silent > thresholdMs {
                s.reading.count += 1
                s.reading.totalMs &+= silent
            }
            return s.reading
        }
    }
}

/// Told by work that takes long that Jarvis runs, about once a second. The model on this phone
/// computes for up to minutes on a thread of its own: a timer that iOS delivers late meanwhile
/// must not pass for a suspension. The driver sets it for the task that calls the model.
enum WorkBeat {
    @TaskLocal static var current: (@Sendable () -> Void)?
}

/// Asked right before a command's bytes leave for the runner: may it still go? A command is
/// decided on a screen; between the decision and the wire lie a few reads of the runner (the
/// lock, the app in front), and iOS can suspend Jarvis in any of them. The driver sets the
/// answer for the task that carries a command out; without one every command may go.
enum CommandPermit {
    @TaskLocal static var stillCurrent: (@Sendable () -> Bool)?

    /// Throws `CommandOutdated` when Jarvis was suspended since the command was decided.
    static func check() throws {
        if let stillCurrent, !stillCurrent() { throw CommandOutdated() }
    }
}

/// A command was not sent: Jarvis was suspended after it was decided, so the screen it was
/// decided on is old.
struct CommandOutdated: Error, CustomStringConvertible {
    var description: String { "not sent: Jarvis was suspended after this was decided" }
}
