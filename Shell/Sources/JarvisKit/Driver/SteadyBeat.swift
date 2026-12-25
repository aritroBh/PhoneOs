import Dispatch
import Foundation

/// Calls `tick` at a steady beat until it is stopped or released.
///
/// A timer of GCD, not a loop over `Task.sleep`: in an app that iOS holds back behind others a
/// sleep of 10 s was measured to end after 42 s, while GCD's timers stayed on time (one report,
/// `docs/research/iphone/cpu-limit.md`). A beat that comes that late reads like a suspension
/// (`SuspensionWatch`): a run would look at the screen again and give a model's reply up for
/// nothing, each time.
final class SteadyBeat: @unchecked Sendable {
    private let timer: any DispatchSourceTimer

    /// `queue` must be a serial one: then two ticks never overlap. The first comes after
    /// `interval`.
    init(every interval: Duration, on queue: DispatchQueue, _ tick: @escaping @Sendable () -> Void) {
        let (seconds, attoseconds) = interval.components
        let nanoseconds = Int(clamping: seconds * 1_000_000_000 + attoseconds / 1_000_000_000)
        // `strict`: iOS may not put it off to save power, but for a tenth of the beat.
        timer = DispatchSource.makeTimerSource(flags: .strict, queue: queue)
        timer.schedule(deadline: .now() + .nanoseconds(nanoseconds), repeating: .nanoseconds(nanoseconds),
                       leeway: .nanoseconds(nanoseconds / 10))
        timer.setEventHandler(handler: tick)
        timer.activate()
    }

    func stop() { timer.cancel() }

    deinit { timer.cancel() }
}
