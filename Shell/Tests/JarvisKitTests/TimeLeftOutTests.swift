import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

// Time that is nobody's: iOS keeps Jarvis suspended, or the phone is locked.
// (docs/reviews/2026-12-24/time-limits.md, TIME-5, 6 and 11.)

/// A clock whose process is suspended now and then: a sleep that ends in such a time ends when
/// the process runs again.
private final class SuspendedTime: Sendable {
    private let nowMs = Mutex<UInt64>(0)
    /// From, to, in milliseconds; in order, not touching.
    let away: [(from: UInt64, to: UInt64)]

    init(_ away: [(from: UInt64, to: UInt64)]) { self.away = away }

    var now: UInt64 { nowMs.withLock { $0 } }
    /// What a `SuspensionWatch` would have counted by now.
    var suspended: UInt64 { away.filter { $0.to <= now }.reduce(0) { $0 + $1.to - $1.from } }

    var clock: DeadlineClock {
        DeadlineClock(now: { .milliseconds(Int64(self.now)) }, sleep: { duration in
            let end = self.now + duration.wholeMilliseconds
            self.nowMs.withLock { now in now = self.away.first { $0.from <= end && end < $0.to }?.to ?? end }
            await Task.yield()
            try Task.checkCancellation()
        })
    }
}

@Suite("Time in which Jarvis is suspended or the phone is locked", .timeLimit(.minutes(1)))
@MainActor
struct TimeLeftOutTests {
    /// How long somebody was waited for who never answers.
    private func awake(_ time: SuspendedTime, limit: UInt64) async -> UInt64 {
        await #expect(throws: DriverIOError.timedOut(.answer, .milliseconds(Int64(limit)))) {
            try await IORace<Bool>().run(kind: .answer, timeout: .milliseconds(Int64(limit)), suspendedMs: { time.suspended }, time: time.clock) {
                try await Task.sleep(for: .seconds(3_600))
                return true
            }
        }
        return time.now - time.suspended
    }

    @Test("ten minutes to answer are ten minutes in which Jarvis runs, however long it was suspended in between (TIME-6)")
    func timeToAnswer() async throws {
        let tenMinutes: UInt64 = 600_000
        let calls: [[(from: UInt64, to: UInt64)]] = [
            [], [(100_000, 1_300_000)], [(1, 28_800_000)], [(599_000, 700_000)],
            [(100_000, 300_000), (400_000, 2_000_000), (2_000_500, 9_000_000)],
        ]
        for away in calls {
            #expect(await awake(SuspendedTime(away), limit: tenMinutes) == tenMinutes, "suspended \(away)")
        }
        // Anywhere, any number of times.
        var random = ShellDice(7)
        for _ in 0..<300 {
            var (at, away) = (UInt64(0), [(from: UInt64, to: UInt64)]())
            for _ in 0..<random.below(6) {
                let from = at + 1 + UInt64(random.below(400_000))
                at = from + 10_000 + UInt64(random.below(5_000_000))
                away.append((from, at))
            }
            #expect(await awake(SuspendedTime(away), limit: tenMinutes) == tenMinutes, "suspended \(away)")
        }
    }

    @Test("a workflow's question is still there after a call of twenty minutes, and the answer counts (TIME-11)")
    func questionAfterACall() async throws {
        let clock = ManualClock()
        let h = AppHarness("question-call", rules: ScriptedOwner.Rules(yes: nil), limits: RunLimits(maxSteps: 24, maxTotalMs: 600_000, maxWaitMs: 60_000),
                           askTimeout: .milliseconds(150), clock: clock)
        defer { h.cleanUp() }
        let w = try h.library.save(WorkflowDraft(name: "Door", steps: [StepDraft(kind: .askOwner, text: "Go on?"), StepDraft(kind: .notify, text: "went on")]))
        guard case .success(let run) = h.runner.start(id: w.id) else { Issue.record("refused"); return }
        try await eventually("the question") { h.center.broker.pending != nil }
        // iOS suspends Jarvis: its clock goes on, nothing else does.
        clock.advance(by: .seconds(1_200))
        try await Task.sleep(for: .milliseconds(400))
        let question = try #require(h.center.broker.pending, "gone before the owner could answer")
        #expect(h.center.broker.answerYesNo(question.id, yes: true))
        let outcome = try await value(of: run, "the workflow")
        #expect(outcome.status == .succeeded, "\(outcome)")
        #expect(h.notifier.posted.withLock { $0 } == ["went on"])
    }

    @Test("a workflow's hour leaves out what a task's ten minutes leave out: two tasks that wait 50 minutes for an unlock, and the last step runs (TIME-5)")
    func lockedTime() async throws {
        let clock = ManualClock()
        let h = AppHarness("workflow-hour", rules: ScriptedOwner.Rules(approve: [.firstUse]), clock: clock, sleep: { clock.advance(by: $0) })
        defer { h.cleanUp() }
        h.center.observe { if case .sessionStarted = $0 { clock.advance(by: .seconds(3_000)) } }
        let w = try h.library.save(WorkflowDraft(name: "Evening", steps: [
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .wait, waitSeconds: 60),
            StepDraft(kind: .runTask, text: "Turn off Wi-Fi"), StepDraft(kind: .notify, text: "all done"),
        ]))
        guard case .success(let run) = h.runner.start(id: w.id) else { Issue.record("refused"); return }
        let outcome = try await value(of: run, "the workflow")
        #expect(outcome.status == .succeeded, "\(outcome)")
        #expect(h.notifier.posted.withLock { $0 } == ["all done"])
        #expect(h.runner.progress?.states == Array(repeating: .done, count: 4))
    }
}
