import Foundation
import Synchronization

/// What a runner says about itself: when it was started, when it could work, when it brought
/// Jarvis to the front, how much it has computed and may, and the memory it could still have. It
/// goes with every snapshot as one of its
/// notes (`RunnerObservation.notes`), and the phone test reads it there. Only numbers.
///
/// All times are milliseconds on the clock both processes read (`RunnerUptimeClock`).
public struct RunnerFacts: Sendable, Equatable {
    /// The process was started; `nil` when the runner could not find out.
    public var startedMs: UInt64?
    /// Its test began. XCTest begins it only after the passcode, and once the runner's app has
    /// left the front.
    public var begunMs: UInt64
    /// Jarvis was in front, the last time this runner brought it there.
    public var openedMs: UInt64?
    /// For that Jarvis was started again, to give it the key.
    public var openedAfresh = false
    /// Processor time of the runner's process so far.
    public var processorMs: UInt64 = 0
    /// What iOS says it allows the runner now (`ProcessorTime.limit`); `nil` when it says nothing.
    public var limit: Limit?
    /// The memory iOS would still give it (`ProcessorTime.freeMemory`); `nil` when it says nothing.
    public var freeMB: UInt64?

    public struct Limit: Sendable, Equatable {
        public var percent: Int
        public var seconds: Int
    }

    public init(startedMs: UInt64?, begunMs: UInt64, openedMs: UInt64? = nil, openedAfresh: Bool = false, processorMs: UInt64 = 0,
                limit: Limit? = nil, freeMB: UInt64? = nil) {
        self.startedMs = startedMs
        self.begunMs = begunMs
        self.openedMs = openedMs
        self.openedAfresh = openedAfresh
        self.processorMs = processorMs
        self.limit = limit
        self.freeMB = freeMB
    }

    private static let start = "runner:"

    public var note: String {
        var parts = [Self.start]
        if let startedMs { parts.append("started=\(startedMs)") }
        parts.append("begun=\(begunMs)")
        if let openedMs { parts += ["opened=\(openedMs)", "afresh=\(openedAfresh)"] }
        parts.append("processor=\(processorMs)")
        if let limit { parts.append("limit=\(limit.percent)/\(limit.seconds)") }
        if let freeMB { parts.append("free=\(freeMB)") }
        return parts.joined(separator: " ")
    }

    /// Reads `note`; `nil` for any other note, and for one that is not whole.
    public init?(note: String) {
        let parts = note.split(separator: " ")
        guard parts.first == Self.start[...], parts.count <= 8 else { return nil }
        var said: [Substring: Substring] = [:]
        for part in parts.dropFirst() {
            let pair = part.split(separator: "=", omittingEmptySubsequences: false)
            guard pair.count == 2, said.updateValue(pair[1], forKey: pair[0]) == nil else { return nil }
        }
        func number(_ name: Substring) -> UInt64?? { said[name].map { UInt64($0) } }
        guard case .some(.some(let begun)) = number("begun"), case .some(.some(let processor)) = number("processor") else { return nil }
        self.init(startedMs: nil, begunMs: begun, processorMs: processor)
        if let said = number("started") {
            guard let said, said <= begun else { return nil }
            startedMs = said
        }
        if let said = number("opened") {
            guard let said, said >= begun else { return nil }
            openedMs = said
        }
        openedAfresh = said["afresh"] == "true"
        if let said = said["limit"] {
            let numbers = said.split(separator: "/").compactMap { Int($0) }
            guard numbers.count == 2, said.count <= 12 else { return nil }
            limit = Limit(percent: numbers[0], seconds: numbers[1])
        }
        if let said = number("free") {
            guard let said else { return nil }
            freeMB = said
        }
    }
}

/// The facts of a running runner: `RunnerHost` writes them, every snapshot reads them.
final class RunnerFactsBook: Sendable {
    private let facts: Mutex<RunnerFacts>
    private let processorSeconds: @Sendable () -> Double
    private let processorLimit: @Sendable () -> (percent: Int, seconds: Int)?
    private let freeMemory: @Sendable () -> UInt64?

    init(_ facts: RunnerFacts, processorSeconds: @escaping @Sendable () -> Double,
         processorLimit: @escaping @Sendable () -> (percent: Int, seconds: Int)?, freeMemory: @escaping @Sendable () -> UInt64?) {
        self.facts = Mutex(facts)
        self.processorSeconds = processorSeconds
        self.processorLimit = processorLimit
        self.freeMemory = freeMemory
    }

    func opened(atMs: UInt64, afresh: Bool) {
        facts.withLock {
            $0.openedMs = atMs
            $0.openedAfresh = afresh
        }
    }

    var now: RunnerFacts {
        let spent = UInt64(max(0, processorSeconds()) * 1_000)
        let limit = processorLimit().map { RunnerFacts.Limit(percent: $0.percent, seconds: $0.seconds) }
        let free = freeMemory().map { $0 / 1_048_576 }
        return facts.withLock {
            $0.processorMs = spent
            $0.limit = limit
            $0.freeMB = free
            return $0
        }
    }
}
