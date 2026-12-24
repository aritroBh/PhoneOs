import Foundation

/// How an app sees its own place on the screen.
public enum AppPlace: Sendable, Equatable {
    /// In front, with nothing over it.
    case front
    /// In front but not ready for touches: it is still opening, or the system has something over
    /// it (the question for the passcode).
    case covered
    /// The Home Screen or another app is in front.
    case background
}

/// Sends the runner's app to the background while XCTest starts.
///
/// XCTest runs UI tests from the background only. A runner opened by its icon is in front. XCTest
/// then tries to send it away itself, waits 30 s, and ends the process when that did not work
/// ("Failed to background test runner within 30.0s"). On iOS 27 its own way often does nothing
/// (docs/research/iphone/runner-alone.md), and no test of ours runs before it succeeds. So the
/// runner leaves by itself, from the moment its code is loaded until its test begins.
///
/// Never while something covers it: that is iOS asking the owner for the passcode that allows UI
/// automation, and leaving would cancel the question, and the start with it.
public struct RunnerBackgrounding: Sendable {
    /// How long the runner must be in front with nothing over it before it leaves. XCTest's own
    /// way, where it works, is quicker, and the owner sees for a moment what was opened.
    public static let patience: Duration = .seconds(2)
    /// Between two looks at the app's place.
    static let poll: Duration = .milliseconds(250)
    /// The question for the passcode stays for about a minute, and XCTest's 30 s come after it.
    /// By then the test runs or the process has ended.
    public static let limit: Duration = .seconds(90)

    private let clock: @Sendable () -> UInt64
    private let sleep: @Sendable (Duration) async -> Void

    public init(
        clock: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs,
        sleep: (@Sendable (Duration) async -> Void)? = nil
    ) {
        self.clock = clock
        self.sleep = sleep ?? { try? await Task.sleep(for: $0) }
    }

    /// Looks at `place` and calls `leave` until the task is cancelled (the test began) or `limit`
    /// is over. Both run on the main actor in one step, as UIKit does: nothing can come over the
    /// app between the look and the leaving.
    @MainActor
    public func run(place: @MainActor () -> AppPlace, leave: @MainActor () -> Void) async {
        let startMs = clock()
        var inFrontSinceMs: UInt64?
        while !Task.isCancelled, clock() &- startMs < Self.limit.wholeMilliseconds {
            if place() == .front {
                let since = inFrontSinceMs ?? clock()
                inFrontSinceMs = since
                if clock() &- since >= Self.patience.wholeMilliseconds {
                    leave()
                    // When it did not work, or the owner opened the app again: another try.
                    inFrontSinceMs = nil
                }
            } else {
                inFrontSinceMs = nil
            }
            await sleep(Self.poll)
        }
    }
}
