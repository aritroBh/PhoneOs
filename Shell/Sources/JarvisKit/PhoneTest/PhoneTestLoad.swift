import Foundation
import JarvisCore
import Synchronization
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

public enum PhoneTestProcessor {
    /// Processor time of all threads of this process since it started, in seconds.
    public static func secondsUsed() -> Double {
        var time = timespec()
        guard clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &time) == 0 else { return 0 }
        return Double(time.tv_sec) + Double(time.tv_nsec) / 1e9
    }
}

/// Runs `body` on a thread of its own and waits for it without holding one of Swift's own
/// threads: the work here lasts seconds.
private func onOwnThread<T: Sendable>(_ body: @escaping @Sendable () throws -> T) async throws -> T {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<T, any Error>) in
        let thread = Thread { continuation.resume(with: Result(catching: body)) }
        // What the engine's threads get when nobody says anything else would be lower than what
        // it needs while the owner waits.
        thread.qualityOfService = .userInitiated
        thread.start()
    }
}

/// A fixed load that needs no model: it multiplies small numbers and adds them up, which is what
/// a quantised model spends most of its time on. Its speed says nothing about tokens; what counts
/// is how it changes with the number of threads, behind another app and with the heat.
public struct PhoneTestFixedLoad: PhoneTestLoad {
    /// Numbers per array: 32 KB, so the work stays in the fastest memory of every core.
    private static let length = 32_768
    /// Rounds between two looks at the clock: two million multiplications, under a millisecond on
    /// the phone.
    private static let rounds = 64

    /// Adds up what the threads did, and resumes the caller after the last one.
    private final class Tally: Sendable {
        private struct State {
            var left: Int
            var rounds = 0
            /// Kept so that the compiler cannot leave the work out.
            var sum: Int32 = 0
        }

        private let state: Mutex<State>
        private let finished: @Sendable (Int) -> Void

        init(threads: Int, finished: @escaping @Sendable (Int) -> Void) {
            state = Mutex(State(left: threads))
            self.finished = finished
        }

        func add(rounds: Int, sum: Int32) {
            let total = state.withLock { s -> Int? in
                s.left -= 1
                s.rounds += rounds
                s.sum &+= sum
                return s.left == 0 ? s.rounds : nil
            }
            if let total { finished(total) }
        }
    }

    public init() {}

    public var kind: PhoneTestWord { "fixed_load" }

    public func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork {
        let started = ContinuousClock.now
        let until = started + duration
        let count = min(max(threads, 1), 16)
        let rounds = await withCheckedContinuation { (continuation: CheckedContinuation<Int, Never>) in
            let tally = Tally(threads: count) { continuation.resume(returning: $0) }
            for _ in 0..<count {
                let thread = Thread {
                    let (rounds, sum) = Self.multiply(until: until)
                    tally.add(rounds: rounds, sum: sum)
                }
                thread.qualityOfService = .userInitiated
                thread.start()
            }
        }
        return PhoneTestWork(
            units: Double(rounds) * Double(Self.length) / 1_000_000, seconds: (ContinuousClock.now - started).inSeconds
        )
    }

    private static func multiply(until: ContinuousClock.Instant) -> (rounds: Int, sum: Int32) {
        let a = (0..<length).map { Int8(truncatingIfNeeded: $0 &* 7 &+ 3) }
        let b = (0..<length).map { Int8(truncatingIfNeeded: $0 &* 13 &+ 5) }
        var done = 0
        var sum: Int32 = 0
        repeat {
            a.withUnsafeBufferPointer { a in
                b.withUnsafeBufferPointer { b in
                    for round in 0..<rounds {
                        // Differs from round to round, so that no round is the same work again.
                        let shift = Int32(truncatingIfNeeded: done &+ round)
                        var part: Int32 = 0
                        for i in 0..<length { part &+= Int32(a[i]) &* Int32(b[i]) }
                        sum = sum &* 31 &+ (part ^ shift)
                    }
                }
            }
            done += rounds
        } while ContinuousClock.now < until
        return (done, sum)
    }
}

/// The installed model, run by the engine Jarvis uses.
public final class PhoneTestModelLoad: PhoneTestLoad {
    private struct Open {
        var threads: Int
        var model: LocalModel
        /// Prompt tokens per second of the last call, to choose the length of the next one.
        var promptRate: Double?
        var calls = 0
    }

    private let path: String
    private let template: LocalModelTemplate
    private let open = Mutex<Open?>(nil)

    /// `path`: a model file that was checked when it was installed.
    public init(path: String, template: LocalModelTemplate = .fromFile) {
        self.path = path
        self.template = template
    }

    public var kind: PhoneTestWord { "model" }

    /// Room for the longest prompt used here and its reply.
    private static let contextTokens: UInt32 = 2_048
    /// Tokens of a reply: one action, as measured in docs/MODEL-EVAL.md, is about this long.
    private static let replyTokens: UInt32 = 40
    /// One line of the prompt is about this many tokens.
    private static let tokensPerLine = 11.0
    private static let system = "You are shown the list of controls of a screen. Answer with one line of JSON that names the control to tap."

    public func prepare(threads: Int) async throws {
        if open.withLock({ $0?.threads }) == threads { return }
        // Two copies of a model do not fit into the memory.
        open.withLock { $0 = nil }
        let (path, template) = (path, template)
        let model = try await onOwnThread {
            let model = try LocalModel.open(path: path, options: LocalModelOptions(
                contextTokens: Self.contextTokens, threads: UInt32(max(threads, 1)), template: template
            ))
            _ = try model.warmUp(system: Self.system)
            return model
        }
        open.withLock { $0 = Open(threads: threads, model: model) }
    }

    public func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork {
        try await prepare(threads: threads)
        var tokens = 0.0, seconds = 0.0
        var prompt = (tokens: 0.0, ms: 0.0), reply = (tokens: 0.0, ms: 0.0)
        repeat {
            guard let (model, call, rate) = open.withLock({ o -> (LocalModel, Int, Double?)? in
                guard o != nil else { return nil }
                o!.calls += 1
                return (o!.model, o!.calls, o!.promptRate)
            }) else { throw PhoneTestProblem.failed }
            // As long as the time allows, once the speed is known; short the first time. A third
            // of the time is left for the reply.
            let left = max(0.5, duration.inSeconds - seconds)
            let lines = min(120, max(12, Int((rate ?? 0) * left * 0.6 / Self.tokensPerLine)))
            let request = LocalRequest(
                system: Self.system, user: Self.screen(lines: lines, call: call), grammar: nil,
                maxReplyTokens: Self.replyTokens, temperature: 0, seed: 1
            )
            let answer = try await onOwnThread { try model.generate(request: request) }
            let fresh = Double(answer.promptTokens - min(answer.reusedTokens, answer.promptTokens))
            prompt = (prompt.tokens + fresh, prompt.ms + Double(answer.promptMs))
            reply = (reply.tokens + Double(answer.replyTokens), reply.ms + Double(answer.replyMs))
            tokens += fresh + Double(answer.replyTokens)
            seconds += Double(answer.promptMs + answer.replyMs) / 1_000
            if answer.promptMs > 0 { open.withLock { $0?.promptRate = fresh * 1_000 / Double(answer.promptMs) } }
            try Task.checkCancellation()
        } while seconds < duration.inSeconds * 0.7
        return PhoneTestWork(
            units: tokens, seconds: seconds,
            promptRate: prompt.ms > 0 ? prompt.tokens * 1_000 / prompt.ms : nil,
            replyRate: reply.ms > 0 ? reply.tokens * 1_000 / reply.ms : nil
        )
    }

    public func finish() async { open.withLock { $0 = nil } }

    /// A made-up screen. `call` changes the first line, so nothing of it is kept from the call
    /// before.
    private static func screen(lines: Int, call: Int) -> String {
        "Screen \(call)\n" + (1...max(lines, 1)).map { "[\($0)] Button \"Item \($0) of list \(call)\"" }.joined(separator: "\n")
    }
}
