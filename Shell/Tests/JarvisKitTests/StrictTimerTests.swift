import Dispatch
import Foundation
import Synchronization
import Testing
@testable import JarvisKit

private final class Ticks: Sendable {
    private let state = Mutex(0)
    var count: Int { state.withLock { $0 } }
    func add() { state.withLock { $0 += 1 } }
}

@Suite("A strict timer", .timeLimit(.minutes(1)))
struct StrictTimerTests {
    /// Lets nothing else run on this thread until `condition` holds, for at most 20 s.
    private static func holdThread(until condition: () -> Bool) {
        let deadline = Date().addingTimeInterval(20)
        while !condition(), Date() < deadline { Thread.sleep(forTimeInterval: 0.001) }
    }

    /// A loop over `Task.sleep` goes on only when one of Swift's shared threads is free. Here
    /// every one of them is held until the timer has fired.
    @Test("goes on while every thread of Swift's pool is busy")
    func busyPool() async {
        let ticks = Ticks()
        let timer = StrictTimer("test.timer", every: .milliseconds(5)) { ticks.add() }
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<ProcessInfo.processInfo.activeProcessorCount {
                group.addTask { Self.holdThread(until: { ticks.count >= 10 }) }
            }
        }
        #expect(ticks.count >= 10)
        timer.cancel()
    }

    @Test("ends when it is cancelled, and when nobody holds it any more", arguments: [true, false])
    func ends(cancelled: Bool) async throws {
        let (ticks, others) = (Ticks(), Ticks())
        var timer: StrictTimer? = StrictTimer("test.timer", every: .milliseconds(5)) { ticks.add() }
        try await waitUntil { ticks.count >= 2 }
        if cancelled { timer?.cancel() } else { timer = nil }
        // The time in which it would have gone on, measured by another one.
        let clock = StrictTimer("test.clock", every: .milliseconds(5)) { others.add() }
        try await waitUntil { others.count >= 5 }
        let last = ticks.count
        try await waitUntil { others.count >= 15 }
        #expect(ticks.count == last)
        clock.cancel()
        timer = nil
    }
}
