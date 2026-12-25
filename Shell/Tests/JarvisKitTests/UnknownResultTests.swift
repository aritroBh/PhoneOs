import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A Settings phone that carries every command out and loses the answer to one of them: it
/// throws what the runner's client throws then.
private final class LostAnswerPhone: PhoneRunner {
    let inner = FakePhone()
    /// The command (1-based, waits not counted) whose answer never comes back.
    let lost: Int
    private let count = Mutex(0)

    init(lost: Int) { self.lost = lost }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        try await inner.snapshot(includeScreenshot: includeScreenshot)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        let result = try await inner.perform(command)
        // Waits are the core's own; only what does something is counted.
        if case .wait = command { return result }
        let number = count.withLock { n -> Int in
            n += 1
            return n
        }
        if number == lost { throw JarvisRunnerError.runnerFailed("act timed out after 16.0 seconds") }
        return result
    }

    var taps: Int {
        inner.commands.count { if case .tap = $0 { return true } else { return false } }
    }
}

/// Runs the Wi-Fi task on `phone` with the real core.
private func runWifiTask(
    _ phone: any PhoneRunner,
    model: FakeModel = FakeModel(),
    tools: any ToolHost = ToolRegistry(),
    toolTimeout: Duration = .seconds(30)
) async throws -> (result: RunResult, events: [Event]) {
    let config = try SessionConfigBuilder.make(
        capabilities: model.capabilities, tools: await tools.toolSpecs(),
        knownApps: [AppInfo(bundleId: settingsBundle, name: "Settings")],
        adjustPolicy: { $0.firstUseApproval = false }
    )
    let deps = DriverDependencies(
        runner: phone, model: model, tools: tools, human: FakeGate(), memory: RecordingMemory(),
        screenshots: ScreenshotStore(), clock: SteppingClock()
    )
    let driver = try SessionDriver(
        config: config, task: TaskSpec(id: "unknown", text: "Turn off Wi-Fi"), memoryJSON: "",
        dependencies: deps,
        configuration: DriverConfiguration(observeRetryDelay: .milliseconds(1), toolTimeout: toolTimeout,
                                           unlockPollInterval: .milliseconds(1), lockWatchInterval: nil)
    )
    let collector = Task { () -> [Event] in
        var all: [Event] = []
        for await update in driver.updates {
            if case .effectCompleted(_, let event) = update { all.append(event) }
        }
        return all
    }
    let result = await driver.run()
    return (result, await collector.value)
}

/// What becomes of a command or a tool that got no answer (docs/ARCHITECTURE.md, *What became
/// of a command*): it may have happened, so the core is told "unknown", looks first, and
/// nothing goes out twice.
@Suite("Commands and tools without an answer (real core)", .timeLimit(.minutes(1)))
struct UnknownResultTests {
    @Test("a tap that was carried out and whose answer got lost is unanswered, not failed, and is not sent again",
          arguments: [1, 2])
    func lostAnswer(number: Int) async throws {
        let phone = LostAnswerPhone(lost: number)
        let model = FakeModel()
        let (result, events) = try await runWifiTask(phone, model: model)
        #expect(result.outcome.status == .success, "\(result.outcome.summary)")
        #expect(phone.inner.page == .wifiOff)
        #expect(phone.taps == 2, "a tap went out twice")
        let unknown = events.compactMap { if case .actResult(let r) = $0, r.failure == .unanswered { return r } else { return nil } }
        #expect(unknown.count == 1)
        #expect(unknown.first?.error?.contains("timed out") == true)
        // The turn after that tap said so.
        let told = model.requests.last?.userParts ?? []
        #expect(told.filter { $0.contains("seems done: no answer from the phone's runner") }.count == 1)
    }

    @Test("a command that never left is a failed one, with the reason")
    func neverSent() async throws {
        struct NoRunner: PhoneRunner {
            let inner = FakePhone()
            func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
                try await inner.snapshot(includeScreenshot: includeScreenshot)
            }
            func perform(_ command: RunnerCommand) async throws -> RunnerResult {
                throw CommandNotSent(JarvisRunnerError.notProvisioned)
            }
        }
        let model = FakeModel { request, call in
            if call == 1 { return try await wifiOffScript(request, call) }
            #expect(request.user.contains("failed: Jarvis's runner has no key on this phone yet"))
            return #"{"thought":"stop","action":"fail","reason":"no runner"}"#
        }
        let (result, events) = try await runWifiTask(NoRunner(), model: model)
        #expect(result.outcome.summary == "no runner")
        let failed = events.compactMap { if case .actResult(let r) = $0 { return r } else { return nil } }
        #expect(failed.count == 1)
        #expect(failed.first?.failure == nil)
    }

    @Test("a tool that does not answer in time is unknown: it may have run")
    func toolTimeout() async throws {
        let latch = Latch()
        let tools = ToolRegistry()
        tools.register(ToolSpecs.spec(name: "slow_tool", description: "Takes its time")) { _ in
            await latch.hang()
            return "too late"
        }
        let model = FakeModel { request, call in
            if call == 1 { return #"{"thought":"tool","action":"call_tool","name":"slow_tool","args":{}}"# }
            #expect(request.user.contains("interrupted: no answer from the tool; it may or may not have happened"))
            return doneJSON
        }
        let (result, events) = try await runWifiTask(FakePhone(), model: model, tools: tools, toolTimeout: .milliseconds(100))
        latch.release()
        // `done` right after it: nobody knows whether the tool ran.
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("no answer came to the last step"))
        #expect(events.contains { if case .toolResult(let r) = $0 { return r.unanswered && !r.ok } else { return false } })
    }
}
