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
        // `strict`: iOS may not put it off to save power, but for a tenth of the beat and never
        // for more than a tenth of a second.
        timer = DispatchSource.makeTimerSource(flags: .strict, queue: queue)
        timer.schedule(deadline: .now() + .nanoseconds(nanoseconds), repeating: .nanoseconds(nanoseconds),
                       leeway: .nanoseconds(min(nanoseconds / 10, 100_000_000)))
        timer.setEventHandler(handler: tick)
        timer.activate()
    }

    func stop() { timer.cancel() }

    deinit { timer.cancel() }

    fileprivate static let sleeps = DispatchQueue(label: "jarvis.driver.sleep", qos: .userInitiated)
}

/// `Task.sleep(for:)` on such a timer, for the driver's pauses and time limits: one that ends
/// minutes late holds a run up for minutes.
func steadySleep(for duration: Duration) async throws {
    try Task.checkCancellation()
    guard duration > .zero else { return }
    let (ends, end) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
    let timer = SteadyBeat(every: duration, on: SteadyBeat.sleeps) { end.yield() }
    defer { timer.stop() }
    for await _ in ends { return }
    // The stream ends without an element only for a task that was cancelled.
    throw CancellationError()
}
