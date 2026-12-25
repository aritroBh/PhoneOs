import Foundation
import JarvisCore
import Synchronization

/// A fixed load that needs no model: it multiplies small numbers and adds them up, which is what
/// a quantised model spends most of its time on. Its speed says nothing about tokens; what counts
/// is how it changes with the number of threads, behind another app and with the heat.
///
/// Its threads stay from one piece of work to the next until `finish`: iOS seems to count the
/// processor time of every thread by itself (docs/research/iphone/cpu-limit.md), and one that has
/// just begun has used none.
public final class PhoneTestFixedLoad: PhoneTestLoad {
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

    private struct Threads {
        var workers: [BlockingWorker] = []
        var made = 0
    }

    private let threads = Mutex(Threads())

    public init() {}

    /// How many there have been (the tests look at it).
    var threadsMade: Int { threads.withLock { $0.made } }

    public var kind: PhoneTestWord { "fixed_load" }

    public func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork {
        let count = min(max(threads, 1), 16)
        let workers = self.threads.withLock { t in
            while t.workers.count < count {
                t.workers.append(BlockingWorker(name: "phone-test.work"))
                t.made += 1
            }
            return Array(t.workers.prefix(count))
        }
        let started = ContinuousClock.now
        let until = started + duration
        let rounds = await withCheckedContinuation { (continuation: CheckedContinuation<Int, Never>) in
            let tally = Tally(threads: count) { continuation.resume(returning: $0) }
            for worker in workers {
                worker.add {
                    let (rounds, sum) = Self.multiply(until: until)
                    tally.add(rounds: rounds, sum: sum)
                }
            }
        }
        return PhoneTestWork(
            units: Double(rounds) * Double(Self.length) / 1_000_000, seconds: (ContinuousClock.now - started).inSeconds
        )
    }

    public func finish() async { threads.withLock { $0.workers = [] } }

    /// The share of a processor a busy thread gets in `duration` after iOS was asked to hold it to
    /// one half; `nil` when iOS does not take that. The thread ends with this call: the hold
    /// cannot be taken back.
    public static func heldShare(for duration: Duration) async -> Double? {
        let worker = BlockingWorker(name: "phone-test.held")
        return try? await worker.run { _ in
            guard ProcessorTime.holdThisThread(toPercent: 50, over: .seconds(1)) else { return nil }
            let started = ContinuousClock.now
            let before = ProcessorTime.usedByThisThread()
            _ = multiply(until: started + duration)
            return (ProcessorTime.usedByThisThread() - before) / (ContinuousClock.now - started).inSeconds
        }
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

/// What the core's `LocalModel` does beside answering: it rests behind another app, and says what
/// it was built with.
public protocol PhoneTestPacedModel: LoadedModel {
    func setInFront(inFront: Bool)
    func info() -> LocalModelInfo
}

extension LocalModel: PhoneTestPacedModel {}

/// The installed model on the engine Jarvis uses, opened with a number of threads of the test's
/// choice. What a task goes through before a model is opened holds here as well: the file is
/// compared with its record, and there must be room for it.
public final class PhoneTestModelLoad: PhoneTestLoad {
    private struct Open {
        var threads: Int
        var model: any LoadedModel
        /// Prompt tokens per second of the last call, to choose the length of the next one.
        var promptRate: Double?
        var calls = 0
    }

    private struct State {
        var open: Open?
        /// A model begins behind another app, as far as it knows.
        var inFront = false
        /// The file that was compared with its record. Comparing means reading all of it, so it is
        /// done once; that it is still the same file is looked at before and after every opening.
        var checked: FileStamp?
    }

    private let model: UsableModel
    private let engine: any LocalModelEngine
    private let memory: any ModelMemoryReading
    private let worker = BlockingWorker(name: PhoneTestModelLoad.threadName)
    private let state = Mutex(State())

    public init(_ model: UsableModel, engine: any LocalModelEngine = CoreLocalEngine(), memory: any ModelMemoryReading) {
        self.model = model
        self.engine = engine
        self.memory = memory
    }

    /// The id of the model (`LocalModelEntry.id`).
    public var id: String { model.entry.id }
    public var kind: PhoneTestWord { "model" }

    /// At most 15 letters: Linux keeps no longer ones, and the tests look at it.
    static let threadName = "phone-test.llm"

    /// Tokens of a reply: one action, as measured in docs/MODEL-EVAL.md, is about this long.
    private static let replyTokens: UInt32 = 40
    /// One line of the prompt is about this many tokens.
    private static let tokensPerLine = 11.0
    private static let system = "You are shown the list of controls of a screen. Answer with one line of JSON that names the control to tap."

    private var paced: (any PhoneTestPacedModel)? { state.withLock { $0.open?.model as? any PhoneTestPacedModel } }

    public var restsByItself: Bool { paced != nil }

    public func setInFront(_ inFront: Bool) {
        state.withLock { $0.inFront = inFront }
        paced?.setInFront(inFront: inFront)
    }

    /// Of the engine's own words only whether three names are in them, without any of which it is
    /// several times slower, and whether it found a device beside the processor: with a graphics
    /// chip it could not work behind another app (`LocalModelInfo.systemInfo`).
    public func facts() -> [PhoneTestReading] {
        guard let info = paced?.info() else { return [] }
        return [
            PhoneTestReading("engine_dotprod", info.systemInfo.contains("DOTPROD = 1")),
            PhoneTestReading("engine_i8mm", info.systemInfo.contains("MATMUL_INT8 = 1")),
            PhoneTestReading("engine_accelerate", info.systemInfo.contains("BLAS")),
            PhoneTestReading("engine_gpu", Self.hasOtherDevice(info.systemInfo)),
        ]
    }

    /// "… | devices: BLAS, CPU"
    private static func hasOtherDevice(_ words: String) -> Bool {
        guard let start = words.range(of: "devices: ") else { return false }
        return words[start.upperBound...].prefix { $0 != "|" }.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
            .contains { !$0.isEmpty && $0 != "BLAS" && $0 != "CPU" }
    }

    public func prepare(threads: Int) async throws {
        if state.withLock({ $0.open?.threads }) == threads { return }
        try await worker.run { [self] stop in
            // Two copies of a model do not fit into the memory.
            state.withLock { $0.open = nil }
            if let free = memory.availableBytes(), free < model.entry.memoryBytes { throw PhoneTestProblem.tooLittleMemory }
            let stamp = try state.withLock({ $0.checked }) ?? model.check(stop: stop)
            state.withLock { $0.checked = stamp }
            guard model.isStill(stamp) else { throw WrongModelFile() }
            let opened = try engine.open(path: model.file.path, options: LocalModelOptions(
                contextTokens: model.entry.windowTokens, threads: UInt32(max(threads, 1)), template: model.entry.template.core
            ))
            guard model.isStill(stamp) else { throw WrongModelFile() }
            (opened as? any PhoneTestPacedModel)?.setInFront(inFront: state.withLock { $0.inFront })
            _ = try opened.warmUp(system: Self.system)
            state.withLock { $0.open = Open(threads: threads, model: opened) }
        }
    }

    public func work(threads: Int, for duration: Duration) async throws -> PhoneTestWork {
        try await prepare(threads: threads)
        var tokens = 0.0, seconds = 0.0, rested = 0.0
        var prompt = (tokens: 0.0, ms: 0.0), reply = (tokens: 0.0, ms: 0.0)
        var costs: [ModelCost] = []
        repeat {
            guard let (model, call, rate) = state.withLock({ s -> (any LoadedModel, Int, Double?)? in
                guard var open = s.open else { return nil }
                open.calls += 1
                s.open = open
                return (open.model, open.calls, open.promptRate)
            }) else { throw PhoneTestProblem.failed }
            // As long as the time allows, once the speed is known; short the first time. A third
            // of the time is left for the reply.
            let left = max(0.5, duration.inSeconds - seconds)
            let lines = min(120, max(12, Int((rate ?? 0) * left * 0.6 / Self.tokensPerLine)))
            let request = LocalRequest(
                system: Self.system, user: Self.screen(lines: lines, call: call), grammar: nil,
                maxReplyTokens: Self.replyTokens, temperature: 0, seed: 1
            )
            let answer = try await withTaskCancellationHandler {
                try await worker.run { _ in try model.generate(request: request) }
            } onCancel: {
                model.cancel()
            }
            let fresh = Double(answer.promptTokens - min(answer.reusedTokens, answer.promptTokens))
            prompt = (prompt.tokens + fresh, prompt.ms + Double(answer.promptMs))
            reply = (reply.tokens + Double(answer.replyTokens), reply.ms + Double(answer.replyMs))
            tokens += fresh + Double(answer.replyTokens)
            seconds += Double(answer.promptMs + answer.replyMs) / 1_000
            rested += Double(answer.waitedMs) / 1_000
            costs.append(answer.cost)
            if answer.promptMs > 0 { state.withLock { $0.open?.promptRate = fresh * 1_000 / Double(answer.promptMs) } }
            try Task.checkCancellation()
            // An engine that says it took no time would be asked for ever.
            if answer.promptMs + answer.replyMs == 0 { break }
        } while seconds < duration.inSeconds * 0.7
        return PhoneTestWork(
            units: tokens, seconds: seconds, rested: rested,
            promptRate: prompt.ms > 0 ? prompt.tokens * 1_000 / prompt.ms : nil,
            replyRate: reply.ms > 0 ? reply.tokens * 1_000 / reply.ms : nil,
            pageReads: Double(costs.reduce(0) { $0 + $1.pageReads }) / Double(costs.count), costs: costs
        )
    }

    public func finish() async {
        // On the model's thread, after what it still does.
        try? await worker.run { [self] _ in state.withLock { $0.open = nil } }
    }

    /// A made-up screen. `call` changes the first line, so nothing of it is kept from the call
    /// before.
    private static func screen(lines: Int, call: Int) -> String {
        "Screen \(call)\n" + (1...max(lines, 1)).map { "[\($0)] Button \"Item \($0) of list \(call)\"" }.joined(separator: "\n")
    }
}
