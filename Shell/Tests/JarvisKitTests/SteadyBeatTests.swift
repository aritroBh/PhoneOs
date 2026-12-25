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

@Suite("A steady beat", .timeLimit(.minutes(1)))
struct SteadyBeatTests {
    /// Lets nothing else run on this thread until `condition` holds, for at most 20 s.
    private static func holdThread(until condition: () -> Bool) {
        let deadline = Date().addingTimeInterval(20)
        while !condition(), Date() < deadline { Thread.sleep(forTimeInterval: 0.001) }
    }

    /// A loop over `Task.sleep` goes on only when one of Swift's shared threads is free. Here
    /// every one of them is held until the beats have come.
    @Test("goes on while every thread of Swift's pool is busy")
    func busyPool() async {
        let ticks = Ticks()
        let beat = SteadyBeat(every: .milliseconds(5), on: DispatchQueue(label: "test.beat")) { ticks.add() }
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<ProcessInfo.processInfo.activeProcessorCount {
                group.addTask { Self.holdThread(until: { ticks.count >= 10 }) }
            }
        }
        #expect(ticks.count >= 10)
        beat.stop()
    }

    @Test("ends when it is stopped, and when nobody holds it any more", arguments: [true, false])
    func ends(stopped: Bool) async throws {
        let (ticks, other) = (Ticks(), Ticks())
        let queue = DispatchQueue(label: "test.beat")
        var beat: SteadyBeat? = SteadyBeat(every: .milliseconds(5), on: queue) { ticks.add() }
        try await waitUntil { ticks.count >= 2 }
        if stopped { beat?.stop() } else { beat = nil }
        // A tick that was on its way.
        queue.sync {}
        let last = ticks.count
        // The time in which it would have gone on, measured by another one.
        let clock = SteadyBeat(every: .milliseconds(5), on: DispatchQueue(label: "test.clock")) { other.add() }
        try await waitUntil { other.count >= 10 }
        #expect(ticks.count == last)
        clock.stop()
        beat = nil
    }
}
