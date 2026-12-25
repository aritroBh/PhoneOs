import Foundation
import Synchronization

/// How late the waits of Swift's tasks end (`Task.sleep`): iOS is reported to let them run late in
/// an app behind another one. Jarvis's beat and the driver's time limits have a timer of their own
/// for that reason (`SteadyBeat`); a workflow's pauses and smaller waits are still made of them.
public protocol PhoneTestWaits: Sendable {
    /// Begins to wait, again and again until `stop`: for a second, and beside it for ten.
    func start()
    /// The most that any has been late since `start`, in milliseconds; `nil` while none has ended.
    func latest() -> PhoneTestLateness
    func stop()
}

public struct PhoneTestLateness: Sendable, Equatable {
    public var short: Double?
    public var long: Double?

    public init(short: Double? = nil, long: Double? = nil) {
        self.short = short
        self.long = long
    }
}

public final class PhoneTestSystemWaits: PhoneTestWaits {
    private struct State {
        var tasks: [Task<Void, Never>] = []
        var latest = PhoneTestLateness()
        /// Goes up at every start and end: a wait of before says nothing any more.
        var run = 0
    }

    private let short: Duration
    private let long: Duration
    private let state = Mutex(State())

    public init(short: Duration = .seconds(1), long: Duration = .seconds(10)) {
        self.short = short
        self.long = long
    }

    deinit { stop() }

    public func start() {
        stop()
        state.withLock { s in
            s.latest = PhoneTestLateness()
            s.tasks = [again(short, \.short, run: s.run), again(long, \.long, run: s.run)]
        }
    }

    public func latest() -> PhoneTestLateness { state.withLock { $0.latest } }

    public func stop() {
        state.withLock { s in
            for task in s.tasks { task.cancel() }
            s.tasks = []
            s.run += 1
        }
    }

    private func again(_ length: Duration, _ kept: WritableKeyPath<PhoneTestLateness, Double?> & Sendable, run: Int) -> Task<Void, Never> {
        Task.detached { [weak self] in
            while !Task.isCancelled {
                let began = ContinuousClock.now
                guard (try? await Task.sleep(for: length)) != nil else { return }
                let late = (ContinuousClock.now - began - length).inSeconds * 1_000
                self?.state.withLock { s in
                    if s.run == run { s.latest[keyPath: kept] = max(s.latest[keyPath: kept] ?? 0, late) }
                }
            }
        }
    }
}
