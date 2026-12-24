import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// Where the time of a run went (`RunTiming`), measured by the driver itself.
@Suite("Run timing", .timeLimit(.minutes(1)))
struct RunTimingTests {
    /// What each effect of `updates` counts as, in order.
    private func parts(_ updates: [DriverUpdate]) -> [RunTiming.Part] {
        updates.compactMap { if case .effect(let effect, _) = $0 { RunTiming.part(effect) } else { nil } }
    }

    @Test("every effect is timed once, under the one who carried it out")
    func everyEffectIsTimed() async throws {
        let h = Harness()
        let (result, updates) = try await h.run()
        let timing = result.timing
        #expect(result.outcome.status == .success)
        #expect(timing.entries.map(\.number) == Array(1...result.effectCount))
        #expect(timing.entries.map(\.part) == parts(updates))
        #expect(timing.entries.count { $0.part == .model } == result.modelCalls)
        #expect(timing.entries.last?.part == .nobody)
        #expect(timing.entries.allSatisfy { $0.core >= .zero && $0.io >= .zero })
        #expect(timing.slowestCoreStep <= timing.core)
    }

    @Test("a slow model is the model's time, not the core's or the runner's")
    func aSlowModelIsTheModelsTime() async throws {
        let pause = Duration.milliseconds(60)
        var h = Harness()
        h.model = FakeModel { request, call in
            try await Task.sleep(for: pause)
            return try await wifiOffScript(request, call)
        }
        let clock = ContinuousClock()
        let start = clock.now
        let (result, _) = try await h.run()
        let whole = clock.now - start
        let timing = result.timing
        // A sleep never ends early, so this is a lower bound on any machine.
        #expect(timing.total(.model) >= pause * result.modelCalls)
        #expect(timing.entries.allSatisfy { $0.part == .model ? $0.io >= pause : true })
        // The parts are stretches of the run that do not overlap.
        let all = RunTiming.Part.allCases.reduce(timing.core) { $0 + timing.total($1) }
        #expect(all <= whole)
    }

    @Test("the first action is counted from the start, and only when something was carried out")
    func firstAction() async throws {
        let h = Harness()
        let (result, _) = try await h.run()
        let first = try #require(result.timing.firstAction)
        // Everything up to and including the first command.
        let commands = result.timing.entries.prefix { $0.part != .model }
        #expect(first >= commands.reduce(.zero) { $0 + $1.core + $1.io })

        var refused = Harness()
        refused.model = FakeModel { _, _ in #"{"thought":"no","action":"fail","reason":"cannot"}"# }
        let (nothing, _) = try await refused.run()
        #expect(nothing.timing.firstAction == nil)
    }

    @Test("the summary names only the parts that took time")
    func summary() {
        var timing = RunTiming()
        #expect(timing.summary == "core 0 ms (slowest step 0 ms)")
        timing.add(.observe(screenshot: false), number: 1, core: .milliseconds(2), io: .milliseconds(1_500), sinceStart: .milliseconds(1_502), sent: false)
        timing.add(.askUser(question: "Which one?"), number: 2, core: .milliseconds(5), io: .seconds(3), sinceStart: .milliseconds(4_507), sent: false)
        #expect(timing.summary == "core 7 ms (slowest step 5 ms), runner 1.5 s, owner 3.0 s")
        #expect(RunTiming.milliseconds(timing.total(.runner)) == 1_500)
    }
}
