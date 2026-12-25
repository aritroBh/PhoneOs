import Foundation
import Testing
@testable import JarvisKit

// How much the runner computes (`RunnerPace`), and when it keeps the phone awake (`KeepAwake`).

@Suite("What the runner may compute")
struct RunnerPaceTests {
    @Test("ordinary work never waits: one second of processor time every three")
    func ordinary() {
        var pace = RunnerPace()
        let rests = (0..<200).map { pace.rest(nowMs: UInt64($0) * 3_000, used: Double($0)) }
        #expect(rests.allSatisfy { $0 == .zero })
        // It runs for days and keeps only what it needs: 20 looks in the minute, and one before it.
        #expect(pace.remembered <= 22)
    }

    /// The case behind it: a loop that asks without a pause kept XCTest at 100 % for 48 s, and iOS
    /// ended the runner.
    @Test("something that goes round and round is held under iOS's limit in every minute")
    func loop() {
        var pace = RunnerPace()
        var now: UInt64 = 0
        var used = 0.0
        var history: [(ms: UInt64, used: Double)] = [(0, 0)]
        while now < 600_000 {
            let rest = pace.rest(nowMs: now, used: used)
            #expect(rest <= RunnerPace.longestRest)
            now += rest.wholeMilliseconds
            // Work that keeps one processor busy for half a second.
            now += 500
            used += 0.5
            history.append((now, used))
            let before = history.last { $0.ms + 60_000 <= now }?.used ?? 0
            #expect(used - before <= 36, "\(used - before) s in the minute up to \(now) ms")
        }
        // It still works about as much as it may.
        #expect(used > 250)
    }

    @Test("a night without work is no credit, and none against it")
    func afterANight() {
        var pace = RunnerPace()
        let rests = [(0, 0), (1_000, 29), (40_000_000, 60), (40_001_000, 61)].map { pace.rest(nowMs: $0.0, used: $0.1) }
        #expect(rests == [.zero, .zero, .zero, .zero])
    }
}

@Suite("Keeping the phone awake while the model computes")
struct KeepAwakeTests {
    /// Jarvis asks every 3 s for `seconds`: when the key was pressed.
    private func presses(_ awake: inout KeepAwake, from start: UInt64 = 0, seconds: UInt64) -> [UInt64] {
        stride(from: start, to: start + seconds * 1_000, by: 3_000).filter { awake.isDue(nowMs: $0) }
    }

    /// The longest time without any use of the phone between `start` and `end`.
    private func longestGap(_ presses: [UInt64], from start: UInt64, to end: UInt64) -> UInt64 {
        zip([start] + presses, presses + [end]).map { $1 - $0 }.max() ?? .max
    }

    @Test("the model thinks for two minutes: the phone is never left alone for 30 s, its shortest setting")
    func thinking() {
        var awake = KeepAwake(nowMs: 0)
        awake.touched(nowMs: 0)
        awake.looked(keyboardVisible: false, nowMs: 2_000)
        let pressed = presses(&awake, seconds: 120)
        #expect(pressed.first == 12_000)
        #expect(longestGap(pressed, from: 0, to: 120_000) <= 15_000)
    }

    @Test("a step every few seconds: the touches do it, no key is pressed")
    func busy() {
        var awake = KeepAwake(nowMs: 0)
        for step in 0..<20 {
            let at = UInt64(step) * 9_000
            awake.touched(nowMs: at)
            awake.looked(keyboardVisible: step % 2 == 0, nowMs: at + 1_000)
            #expect(presses(&awake, from: at + 2_000, seconds: 7).isEmpty)
        }
    }

    @Test("with a keyboard up the key comes late and seldom, and still in time")
    func keyboard() {
        var awake = KeepAwake(nowMs: 0)
        awake.touched(nowMs: 0)
        awake.looked(keyboardVisible: true, nowMs: 1_500)
        let pressed = presses(&awake, seconds: 120)
        #expect(pressed.first! >= 20_000)
        #expect(longestGap(pressed, from: 0, to: 120_000) < 30_000)
        #expect(pressed.count <= 5)
    }

    @Test("after a press the next look waits until the keyboard is back; without one it does not")
    func waits() {
        var awake = KeepAwake(nowMs: 0)
        awake.looked(keyboardVisible: true, nowMs: 0)
        #expect(awake.wait(nowMs: 0) == .zero)
        let pressed = awake.isDue(nowMs: 21_000)
        #expect(pressed)
        #expect(awake.wait(nowMs: 21_000) == .milliseconds(1_500))
        #expect(awake.wait(nowMs: 22_000) == .milliseconds(500))
        #expect(awake.wait(nowMs: 22_500) == .zero)

        var plain = KeepAwake(nowMs: 0)
        let pressedToo = plain.isDue(nowMs: 10_000)
        #expect(pressedToo)
        #expect(plain.wait(nowMs: 10_000) == .zero)
    }

    @Test("a press is not due twice")
    func once() {
        var awake = KeepAwake(nowMs: 0)
        let due = [10_000, 10_000, 19_999, 20_000].map { awake.isDue(nowMs: $0) }
        #expect(due == [true, false, false, true])
    }
}
