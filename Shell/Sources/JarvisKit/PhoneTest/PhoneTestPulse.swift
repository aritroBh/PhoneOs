import Foundation
import Synchronization

/// How much memory iOS leaves to this process, in bytes. `free` is `nil` where the system does
/// not say (not an iPhone).
public struct PhoneTestMemory: Sendable, Equatable {
    public var free: UInt64?
    public var used: UInt64

    public init(free: UInt64?, used: UInt64) {
        self.free = free
        self.used = used
    }

    /// Counted as the phone counts (1 MB = 1,048,576 bytes): iOS's limits are round in these.
    static func megabytes(_ bytes: UInt64) -> Double { Double(bytes) / 1_048_576 }
}

/// `ProcessInfo.ThermalState`, which Linux does not have.
public enum PhoneTestHeat: Int, Codable, Sendable, Comparable {
    case nominal, fair, serious, critical

    public static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }
}

/// What can be read about this process at any moment and from any thread, without asking anyone.
public struct PhoneTestMeters: Sendable {
    /// Milliseconds since the iPhone was started, sleep included (`RunnerUptimeClock`).
    public var uptimeMs: @Sendable () -> UInt64
    public var date: @Sendable () -> Date
    /// Processor time of all threads of this process so far, in seconds.
    public var processorSeconds: @Sendable () -> Double
    /// What iOS says it allows now (`ProcessorTime.limit`).
    public var processorLimit: @Sendable () -> (percent: Int, seconds: Int)?
    public var memory: @Sendable () -> PhoneTestMemory
    public var heat: @Sendable () -> PhoneTestHeat

    public init(
        uptimeMs: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs,
        date: @escaping @Sendable () -> Date = { Date() },
        processorSeconds: @escaping @Sendable () -> Double = ProcessorTime.used,
        processorLimit: @escaping @Sendable () -> (percent: Int, seconds: Int)? = ProcessorTime.limit,
        memory: @escaping @Sendable () -> PhoneTestMemory,
        heat: @escaping @Sendable () -> PhoneTestHeat
    ) {
        self.uptimeMs = uptimeMs
        self.date = date
        self.processorSeconds = processorSeconds
        self.processorLimit = processorLimit
        self.memory = memory
        self.heat = heat
    }
}

/// One sign of life, with what explains an end that follows it.
public struct PhoneTestBeat: Codable, Sendable, Equatable {
    /// `PhoneTestMeters.uptimeMs`.
    public var uptimeMs: UInt64
    public var date: Date
    public var step: PhoneTestStepID?
    /// Another app was in front.
    public var behind: Bool
    /// Processor seconds of this process in the 60 seconds before.
    public var processor60: Double
    /// Free memory in MB, when iOS says it.
    public var freeMB: Double?
    public var usedMB: Double
    public var heat: PhoneTestHeat
    /// iOS warned about memory less than ten seconds before.
    public var memoryWarning: Bool
    /// iOS told Jarvis that it is being closed.
    public var closing: Bool

    // Over the whole test so far, also over the starts in between.

    /// Seconds spent behind another app.
    public var behindSeconds: Double
    /// The longest time without a pulse while Jarvis was behind another app and went on
    /// afterwards: iOS had stopped it.
    public var longestGapSeconds: Double
    /// How many gaps longer than `PhoneTestPulse.gap` there were.
    public var gaps: Int
    /// The most processor seconds in any 60 behind another app.
    public var highest60: Double
}

/// Writes the pulse once a second for as long as the test runs, on a thread of its own: a busy
/// main thread is not a sleeping Jarvis.
public final class PhoneTestPulse: Sendable {
    static let interval: Duration = .seconds(1)
    /// A pulse that is this late means that iOS had stopped the process: a loaded processor delays
    /// a thread by far less.
    static let gap: Duration = .seconds(5)
    /// What iOS looks at.
    static let window: Duration = .seconds(60)

    private struct State {
        var step: PhoneTestStepID?
        var behind = false
        var closing = false
        var warnedAtMs: UInt64?
        var lastMs: UInt64?
        /// Uptime and processor seconds at every pulse of the last 60 seconds.
        var samples: [(ms: UInt64, seconds: Double)] = []
        var behindSeconds = 0.0
        var longestGapSeconds = 0.0
        var gaps = 0
        var highest60 = 0.0
        var running = false
    }

    private let store: PhoneTestStore
    private let meters: PhoneTestMeters
    private let state = Mutex(State())

    init(store: PhoneTestStore, meters: PhoneTestMeters) {
        self.store = store
        self.meters = meters
    }

    /// Goes on counting where an earlier start of Jarvis stopped.
    func goOn(from last: PhoneTestBeat?) {
        state.withLock { s in
            s.behindSeconds = last?.behindSeconds ?? 0
            s.longestGapSeconds = last?.longestGapSeconds ?? 0
            s.gaps = last?.gaps ?? 0
            s.highest60 = last?.highest60 ?? 0
            s.lastMs = nil
            s.samples = []
        }
    }

    func set(step: PhoneTestStepID?) { state.withLock { $0.step = step } }

    /// Whether another app is in front, as the app hears it from iOS.
    func set(behind: Bool) {
        guard state.withLock({ $0.behind != behind }) else { return }
        // The time up to now belongs to what was in front until now.
        beat()
        state.withLock { $0.behind = behind }
        beat()
    }

    /// iOS warned about memory.
    func memoryWarning() {
        let now = meters.uptimeMs()
        state.withLock { $0.warnedAtMs = now }
        beat()
    }

    /// iOS says that Jarvis is being closed.
    func closing() {
        state.withLock { $0.closing = true }
        beat()
    }

    /// Processor seconds of this process in the last 60, now.
    var processor60: Double {
        let now = meters.uptimeMs()
        let seconds = meters.processorSeconds()
        return state.withLock { Self.used($0.samples, until: now, seconds) }
    }

    /// The counts so far.
    var totals: (behindSeconds: Double, longestGapSeconds: Double, gaps: Int, highest60: Double) {
        state.withLock { ($0.behindSeconds, $0.longestGapSeconds, $0.gaps, $0.highest60) }
    }

    /// One pulse.
    func beat() {
        let now = meters.uptimeMs()
        let seconds = meters.processorSeconds()
        let memory = meters.memory()
        let beat = state.withLock { s -> PhoneTestBeat in
            if let last = s.lastMs, now >= last {
                let since = Double(now - last) / 1_000
                if s.behind {
                    s.behindSeconds += since
                    if since >= Self.gap.inSeconds {
                        s.gaps += 1
                        s.longestGapSeconds = max(s.longestGapSeconds, since)
                    }
                }
            }
            s.lastMs = now
            s.samples.append((now, seconds))
            // One sample older than the window stays: the window begins after it.
            let begin = now &- min(now, Self.window.wholeMilliseconds)
            while s.samples.count > 2, s.samples[1].ms <= begin { s.samples.removeFirst() }
            let used = Self.used(s.samples, until: now, seconds)
            if s.behind { s.highest60 = max(s.highest60, used) }
            return PhoneTestBeat(
                uptimeMs: now, date: meters.date(), step: s.step, behind: s.behind, processor60: PhoneTestValue.rounded(used),
                freeMB: memory.free.map { PhoneTestValue.rounded(PhoneTestMemory.megabytes($0)) },
                usedMB: PhoneTestValue.rounded(PhoneTestMemory.megabytes(memory.used)), heat: meters.heat(),
                memoryWarning: s.warnedAtMs.map { now >= $0 && now - $0 < 10_000 } ?? false, closing: s.closing,
                behindSeconds: PhoneTestValue.rounded(s.behindSeconds), longestGapSeconds: PhoneTestValue.rounded(s.longestGapSeconds),
                gaps: s.gaps, highest60: PhoneTestValue.rounded(s.highest60)
            )
        }
        store.savePulse(beat)
    }

    /// The processor seconds between the beginning of the window and now. When no sample lies
    /// exactly there, what was used between the two around it is taken as spread evenly.
    static func used(_ samples: [(ms: UInt64, seconds: Double)], until now: UInt64, _ seconds: Double) -> Double {
        let begin = now &- min(now, window.wholeMilliseconds)
        let points = samples + [(now, seconds)]
        guard let i = points.lastIndex(where: { $0.ms <= begin }) else { return max(0, seconds - points[0].seconds) }
        guard i + 1 < points.count, points[i + 1].ms > points[i].ms else { return 0 }
        let (a, b) = (points[i], points[i + 1])
        let atBegin = a.seconds + (b.seconds - a.seconds) * Double(begin - a.ms) / Double(b.ms - a.ms)
        return max(0, seconds - atBegin)
    }

    /// Beats once a second until `stop()`.
    func start() {
        let already = state.withLock { s -> Bool in
            defer { s.running = true }
            return s.running
        }
        guard !already else { return }
        let thread = Thread { [weak self] in
            while let self, self.state.withLock({ $0.running }) {
                self.beat()
                Thread.sleep(forTimeInterval: Self.interval.inSeconds)
            }
        }
        thread.name = "jarvis.phone-test.pulse"
        thread.qualityOfService = .userInitiated
        thread.start()
    }

    func stop() { state.withLock { $0.running = false } }
}

extension Duration {
    var inSeconds: Double {
        let (seconds, attoseconds) = components
        return Double(seconds) + Double(attoseconds) / 1e18
    }
}
