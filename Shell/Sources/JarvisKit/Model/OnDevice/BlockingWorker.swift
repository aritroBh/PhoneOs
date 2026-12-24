import Foundation
import Synchronization

/// A request to stop that a job on another thread can look at.
final class StopFlag: Sendable {
    private let value = Atomic(false)

    var isSet: Bool { value.load(ordering: .acquiring) }
    func set() { value.store(true, ordering: .releasing) }

    /// Throws `CancellationError` once the flag is set.
    func check() throws {
        if isSet { throw CancellationError() }
    }
}

/// One thread of its own that runs blocking jobs, one at a time and in order: loading a
/// model, generating with it, reading a file of several gigabytes. Swift's shared pool has
/// about one thread per processor core and expects each job to give its thread back within
/// moments, so a job that takes seconds must not run there, and never on the main thread.
final class BlockingWorker: Sendable {
    /// The thread's stack. iOS gives a thread other than the main one 512 KB; a model
    /// runtime recurses (a grammar is matched rule inside rule), so this thread gets what
    /// the main thread of a desktop program usually has.
    static let stackBytes = 8 << 20

    private let queue = JobQueue()

    init(name: String) {
        let queue = queue
        let started = DispatchSemaphore(value: 0)
        let thread = Thread {
            // Named from inside and once `start` has returned: on Linux a name given before
            // that is lost, always from outside and now and then from inside.
            started.wait()
            Thread.current.name = name
            queue.work()
        }
        thread.stackSize = Self.stackBytes
        thread.qualityOfService = .userInitiated
        thread.start()
        started.signal()
    }

    /// The thread ends after the jobs it already has.
    deinit { queue.close() }

    /// Runs `job` after the ones before it.
    func add(_ job: @escaping @Sendable () -> Void) { queue.add(job) }

    /// How many jobs wait behind the one that runs (tests look at it).
    var waiting: Int { queue.waiting }

    /// Runs `job` on the thread and returns its result. When the calling task is cancelled
    /// the caller gets `CancellationError` at once: a job that has not begun is skipped, and
    /// one that runs finds its flag set and may end early (its result is dropped).
    func run<T: Sendable>(_ job: @escaping @Sendable (StopFlag) throws -> T) async throws -> T {
        let stop = StopFlag()
        let answer = FirstAnswer<T>()
        return try await withTaskCancellationHandler {
            add {
                guard !stop.isSet else { return }
                answer.give(Result { try job(stop) })
            }
            return try await answer.wait()
        } onCancel: {
            stop.set()
            answer.give(.failure(CancellationError()))
        }
    }
}

/// A result that several sides may give; the first one counts. One waiter.
final class FirstAnswer<T: Sendable>: Sendable {
    private enum State {
        case open
        case waiting(CheckedContinuation<T, any Error>)
        case given(Result<T, any Error>)
        case done
    }

    private let state = Mutex(State.open)

    /// Gives the answer; `false` when there already was one.
    @discardableResult
    func give(_ result: Result<T, any Error>) -> Bool {
        let (first, waiter) = state.withLock { state -> (Bool, CheckedContinuation<T, any Error>?) in
            switch state {
            case .open:
                state = .given(result)
                return (true, nil)
            case .waiting(let continuation):
                state = .done
                return (true, continuation)
            case .given, .done:
                return (false, nil)
            }
        }
        waiter?.resume(with: result)
        return first
    }

    /// Waits for the answer (once).
    func wait() async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            let early = state.withLock { state -> Result<T, any Error>? in
                if case .given(let result) = state {
                    state = .done
                    return result
                }
                state = .waiting(continuation)
                return nil
            }
            if let early { continuation.resume(with: early) }
        }
    }
}

/// The jobs of a `BlockingWorker`. Its own object, so that the thread keeps the queue alive
/// and not the worker (whose end is what closes the queue).
private final class JobQueue: Sendable {
    private struct State {
        var jobs: [@Sendable () -> Void] = []
        var closed = false
    }

    private let state = Mutex(State())
    /// Counts the jobs added, plus one for `close`.
    private let ready = DispatchSemaphore(value: 0)

    var waiting: Int { state.withLock { $0.jobs.count } }

    func add(_ job: @escaping @Sendable () -> Void) {
        state.withLock { $0.jobs.append(job) }
        ready.signal()
    }

    func close() {
        state.withLock { $0.closed = true }
        ready.signal()
    }

    /// The thread's loop: ends when the queue is closed and empty.
    func work() {
        while true {
            ready.wait()
            let job = state.withLock { $0.jobs.isEmpty ? nil : $0.jobs.removeFirst() }
            guard let job else {
                if state.withLock({ $0.closed }) { return }
                continue
            }
            #if canImport(ObjectiveC)
            // A thread without a run loop never empties its autorelease pool by itself.
            autoreleasepool { job() }
            #else
            job()
            #endif
        }
    }
}
