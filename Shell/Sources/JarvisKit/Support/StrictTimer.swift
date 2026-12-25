import Dispatch
import Foundation

/// Calls a function every so often, from a queue of its own, until it is cancelled or let go.
///
/// For whatever has to notice that time has passed while Jarvis is behind another app. iOS may
/// deliver an app's timers late there, a `Task.sleep` among them (one report: 42 s for 10 s,
/// docs/research/iphone/cpu-limit.md). Its kernel holds back every kind of timer but the strict
/// ones.
final class StrictTimer: Sendable {
    /// Not marked as `Sendable` by Dispatch. It is set up before anybody else has it, and
    /// `cancel` may be called from any thread.
    nonisolated(unsafe) private let source: any DispatchSourceTimer

    init(_ name: String, every interval: Duration, _ fire: @escaping @Sendable () -> Void) {
        let source = DispatchSource.makeTimerSource(flags: .strict, queue: DispatchQueue(label: name, qos: .userInitiated))
        let step = DispatchTimeInterval.milliseconds(max(1, Int(clamping: interval.wholeMilliseconds)))
        source.schedule(deadline: .now() + step, repeating: step, leeway: .nanoseconds(0))
        source.setEventHandler(handler: fire)
        source.resume()
        self.source = source
    }

    /// No call begins afterwards; one that runs goes to its end.
    func cancel() { source.cancel() }

    deinit { source.cancel() }
}
