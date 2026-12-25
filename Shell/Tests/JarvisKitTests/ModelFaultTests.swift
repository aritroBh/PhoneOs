import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit
#if canImport(Glibc)
import Glibc
#endif

// Whole tasks while the model fails: the real core and driver over the fake phone, with a
// model that goes wrong at a chosen call, or at every call. Checked on what reaches the phone,
// on how much work is spent, and on what the owner reads.

/// How one answer of the model goes wrong.
private enum ModelFault: String, CaseIterable, Sendable {
    /// Never answers, deaf to cancellation.
    case noAnswer
    /// Answers after its deadline, when the next request is already open.
    case answersLate
    case fails
    case empty
    case half
    case notUTF8Text
    /// 10 MB of prose without an action.
    case tenMegabytesOfProse
    /// A thought of 10 MB that never closes.
    case tenMegabytesUnclosed
    /// 10 MB of brackets.
    case tenMegabytesOfBrackets
    /// The right action, 100,000 times.
    case repeatsItself
    case twoActions
    case unknownElement
    case absurdNumbers
    /// Types 100,000 characters.
    case typesABook
    /// Waits for thirty years.
    case waitsForEver

    /// What the model says; `right`: what it would have said.
    func answer(_ right: String) -> String {
        switch self {
        case .noAnswer, .answersLate, .fails: right
        case .empty: ""
        case .half: String(right.prefix(right.count / 2))
        case .notUTF8Text: String(decoding: [0xFF, 0xC0, 0x00, 0x7B] as [UInt8], as: UTF8.self) + right.dropFirst()
        case .tenMegabytesOfProse: String(repeating: "I am thinking about it. ", count: 10_000_000 / 24)
        case .tenMegabytesUnclosed: #"{"thought":""# + String(repeating: "a", count: 10_000_000)
        case .tenMegabytesOfBrackets: String(repeating: "[{", count: 5_000_000)
        case .repeatsItself: String(repeating: right + "\n", count: 100_000)
        case .twoActions: right + #" {"thought":"and","action":"done","summary":"done"}"#
        case .unknownElement: tapJSON(4_000_000_000)
        case .absurdNumbers: #"{"thought":"x","action":"tap_point","x":1e999,"y":-1e308}"#
        case .typesABook: #"{"thought":"x","action":"type","text":""# + String(repeating: "book ", count: 20_000) + #"","submit":true}"#
        case .waitsForEver: #"{"thought":"x","action":"wait","ms":999999999999}"#
        }
    }
}

/// Reads the screen like `wifiOffScript`, but says "done" only when it sees the switch off.
private func honestAnswer(_ request: ModelRequest) async throws -> String {
    let screen = PromptScreen(prompt: request.user)
    let off = ElementQuery("Wi-Fi", match: .exact, roles: ["Switch"], isOn: false).find(in: screen) != nil
    let reply = try await wifiOffScript(request, 1)
    return reply == doneJSON && !off ? #"{"thought":"not there yet","action":"wait","ms":10}"# : reply
}

@Suite("The model fails in the middle of a task", .timeLimit(.minutes(1)))
struct ModelFaultTests {
    private struct Run: Sendable {
        var result: RunResult
        var acts: [RunnerCommand]
        var commands: [RunnerCommand]
        var page: Page
        var calls: Int
    }

    private static func run(_ model: FakeModel, inferTimeout: Duration = .seconds(20)) async throws -> Run {
        var h = Harness()
        h.model = model
        h.configuration.inferTimeout = inferTimeout
        h.configuration.lockWatchInterval = nil
        let (result, updates) = try await h.run()
        return Run(result: result, acts: updates.compactMap { if case .effect(.act(let c, _), _) = $0 { c } else { nil } },
                   commands: h.phone.commands, page: h.phone.page, calls: model.callCount)
    }

    /// The answer is wrong at call `at` (every call when `nil`).
    private static func run(_ fault: ModelFault, at: Int?) async throws -> Run {
        let latch = Latch()
        defer { latch.release() }
        let model = FakeModel { request, call in
            let right = try await honestAnswer(request)
            guard at == nil || call == at else { return right }
            switch fault {
            case .noAnswer:
                await latch.hang()
                return right
            case .answersLate:
                // The answer to this request, given when the next one is open: a tap where the
                // next screen has something else.
                await Task.detached { try? await Task.sleep(for: .milliseconds(120)) }.value
                return right
            case .fails: throw InjectedError(message: "the model server is loading the model")
            default: return fault.answer(right)
            }
        }
        let waits = fault == .noAnswer || fault == .answersLate
        return try await run(model, inferTimeout: waits ? .milliseconds(60) : .seconds(20))
    }

    private static func check(_ run: Run, _ name: String) throws {
        let policy = try defaultPolicy()
        #expect(run.commands.count == run.acts.count, "\(name): \(run.acts.count) commands given, \(run.commands.count) reached the phone")
        if run.result.outcome.status == .success { #expect(run.page == .wifiOff, "\(name): done, with Wi-Fi \(run.page)") }
        // Every action is a step; every model call belongs to a step, a parse retry or a repeated
        // request, and those are capped per step.
        #expect(run.result.outcome.steps <= policy.maxSteps, "\(name): \(run.result.outcome.steps) steps")
        #expect(run.calls <= Int(policy.maxSteps + 1) * Int(policy.maxParseRetries + 4), "\(name): \(run.calls) model calls")
        let summary = run.result.outcome.summary
        #expect(!summary.isEmpty && summary.count <= 400, "\(name): \(summary.count) characters: \(summary.prefix(400))")
        for word in notForTheOwner { #expect(!summary.contains(word), "\(name): \(summary)") }
        for command in run.commands {
            switch command {
            case .tap(let x, let y): #expect((0...393).contains(x) && (0...852).contains(y), "\(name): a tap at \(x), \(y)")
            case .wait(let ms): #expect(ms <= 60_000, "\(name): a wait of \(ms) ms")
            case .typeText(let text): #expect(text.count <= 10_000, "\(name): \(text.count) characters typed")
            default: break
            }
        }
    }

    @Test("one bad answer, at every call, in every way: the task ends, and what reached the phone is what the core gave")
    func once() async throws {
        let healthy = try await Self.run(FakeModel { request, _ in try await honestAnswer(request) })
        #expect(healthy.result.outcome.status == .success && healthy.calls == 3)
        for fault in ModelFault.allCases {
            for at in 1...healthy.calls {
                let run = try await Self.run(fault, at: at)
                try Self.check(run, "\(fault) at call \(at)")
            }
        }
    }

    @Test("the same bad answer for ever: the task ends by itself")
    func forEver() async throws {
        for fault in ModelFault.allCases {
            let run = try await Self.run(fault, at: nil)
            try Self.check(run, "\(fault) for ever")
            // What can still be read is used: the repeated action, the object after the bad bytes.
            let readable = fault == .repeatsItself || fault == .notUTF8Text
            #expect((run.result.outcome.status == .success) == readable, "\(fault): \(run.result.outcome)")
        }
        // Well formed, and always the same.
        let stuck = [
            tapJSON(1), tapJSON(2),
            #"{"thought":"x","action":"scroll","direction":"down"}"#,
            #"{"thought":"x","action":"look"}"#,
            #"{"thought":"x","action":"wait","ms":10}"#,
            #"{"thought":"x","action":"press_home"}"#,
            #"{"thought":"x","action":"ask_user","question":"Which one?"}"#,
            #"{"thought":"x","action":"open_app","app":"Settings"}"#,
            #"{"thought":"x","action":"open_app","app":"No such app"}"#,
            #"{"thought":"x","action":"call_tool","name":"nothing","args":{}}"#,
        ]
        for reply in stuck {
            let run = try await Self.run(FakeModel { _, _ in reply })
            try Self.check(run, "always \(reply)")
            #expect(run.result.outcome.status != .success, "\(reply): \(run.result.outcome)")
        }
    }

    @Test("a view that falls behind still sees every prompt and answer in its place")
    func slowListener() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-slow-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        let live = Mutex(LiveRun(maxSteps: 40))
        let order = Mutex<[String]>([])
        let outcome = await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: FakeGate()) { event in
            // Slower than the whole run: everything after the first event waits here.
            usleep(3_000)
            live.withLock { $0.apply(event) }
            switch event {
            case .update(.effect(.infer, _)): order.withLock { $0.append("asked") }
            case .prompt: order.withLock { $0.append("prompt") }
            case .reply: order.withLock { $0.append("reply") }
            case .update(.effectCompleted(.infer, _)): order.withLock { $0.append("answered") }
            default: break
            }
        }
        guard case .finished(_, let result) = outcome else { Issue.record("\(outcome)"); return }
        #expect(result.modelCalls == 3)
        #expect(order.withLock { $0 } == Array(repeating: ["asked", "prompt", "reply", "answered"], count: 3).flatMap(\.self))
        // The labels come from the screen the step was chosen on.
        #expect(live.withLock { $0.steps.map(\.label) } == ["Tap \u{201C}Wi-Fi\u{201D}", "Tap \u{201C}Wi-Fi\u{201D}"])
    }
}
