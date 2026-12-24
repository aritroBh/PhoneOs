import Foundation
import Synchronization

/// Whether the command that is being carried out may still touch the phone.
///
/// Between the arrival of a command and its gesture lie checks, and a hung app can hold each of
/// them for minutes. Jarvis gets its answer in time all the same, and then the gesture must not
/// follow. Both sides ask this object, and whoever comes first decides: the runner takes the
/// permit directly before every event, in the same step; the one who answers Jarvis gives it up.
/// So a command that was reported as not carried out never is, and one that had begun is
/// reported as that.
public final class GesturePermit: Sendable {
    /// The permit of the command this task carries out. `nil` where nobody answers in the
    /// runner's place (the simulator's tests call it directly); then only the task's own end
    /// counts.
    @TaskLocal static var current: GesturePermit?

    private struct State {
        var begun: Bool
        var givenUp = false
    }

    private let state: Mutex<State>
    private let untilMs: UInt64
    private let clock: @Sendable () -> UInt64

    /// No event goes out after `untilMs` of `clock`, whether somebody gave the permit up or not:
    /// iOS can suspend the runner, and nobody knows what runs first when it goes on. `begun`:
    /// from the start, for a runner that does not ask.
    init(untilMs: UInt64, begun: Bool = false, clock: @escaping @Sendable () -> UInt64) {
        self.untilMs = untilMs
        self.clock = clock
        state = Mutex(State(begun: begun))
    }

    /// Asked directly before every event of a command, in the same step. `false`: send nothing.
    public static func take() -> Bool {
        guard !Task.isCancelled else { return false }
        return current?.ask(toBegin: true) ?? true
    }

    /// Whether `take()` would allow an event now. For the checks before it: they are worth
    /// nothing when it would not.
    public static var isOpen: Bool {
        guard !Task.isCancelled else { return false }
        return current?.ask(toBegin: false) ?? true
    }

    private func ask(toBegin: Bool) -> Bool {
        let now = clock()
        return state.withLock { s in
            guard !s.givenUp, now <= untilMs else { return false }
            if toBegin { s.begun = true }
            return true
        }
    }

    /// Whether an event may have gone out.
    var begun: Bool { state.withLock { $0.begun } }

    /// No event goes out from now on. Returns `begun`.
    func giveUp() -> Bool {
        state.withLock { s in
            s.givenUp = true
            return s.begun
        }
    }
}
