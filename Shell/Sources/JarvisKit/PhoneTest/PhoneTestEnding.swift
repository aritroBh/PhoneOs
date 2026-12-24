import Foundation

/// How often iOS ended this app, by reason, as MetricKit counts it. iOS hands these numbers over
/// at most once a day, so they often come only the day after; `reports` come at the next start.
public struct PhoneTestExitCounts: Codable, Sendable, Equatable {
    /// Behind another app, for too much processor time.
    public var processor = 0
    /// For more memory than one app may have.
    public var memoryLimit = 0
    /// Because another app needed the memory.
    public var memoryPressure = 0
    /// Because it did not react (the watchdog).
    public var hung = 0
    /// Crashes of every kind.
    public var crashed = 0
    /// Behind another app, as iOS does with every app that it no longer needs.
    public var ordinary = 0
    /// Reports of too much processor time, fatal or not.
    public var processorReports = 0

    public init() {}

    static func - (a: Self, b: Self) -> Self {
        var difference = Self()
        difference.processor = max(0, a.processor - b.processor)
        difference.memoryLimit = max(0, a.memoryLimit - b.memoryLimit)
        difference.memoryPressure = max(0, a.memoryPressure - b.memoryPressure)
        difference.hung = max(0, a.hung - b.hung)
        difference.crashed = max(0, a.crashed - b.crashed)
        difference.ordinary = max(0, a.ordinary - b.ordinary)
        difference.processorReports = max(0, a.processorReports - b.processorReports)
        return difference
    }
}

/// Why Jarvis ended in the middle of a step: what the last pulse says, and what iOS counted.
public struct PhoneTestEnding: Codable, Sendable, Equatable {
    public enum Cause: String, Codable, Sendable {
        /// iOS ended it for too much processor time behind another app.
        case processor
        /// iOS ended it for its memory.
        case memory
        /// It did not react any more.
        case hung
        case crashed
        /// The iPhone was restarted.
        case restarted
        /// The owner closed it.
        case closed
        /// The runner opened it afresh, which ends the one that runs.
        case reopened
        case unknown

        /// In the report, after "Jarvis ended".
        public var words: String {
            switch self {
            case .processor: "because of too much processor time"
            case .memory: "because of its memory"
            case .hung: "because it did not react"
            case .crashed: "by a crash"
            case .restarted: "because the iPhone was restarted"
            case .closed: "because it was closed"
            case .reopened: "because the runner opened it again"
            case .unknown: "for a reason that is not known"
            }
        }
    }

    /// Read off the last pulse.
    public var byPulse: Cause
    /// Counted by iOS; `nil` when it has not said anything (yet).
    public var bySystem: Cause?
    /// How long the step had run at the last pulse.
    public var afterSeconds: Double?
    /// Processor seconds in the 60 before the last pulse.
    public var processor60: Double?
    /// Free memory at the last pulse, in MB.
    public var freeMB: Double?

    /// iOS's own word counts more than a conclusion.
    public var cause: Cause { bySystem ?? byPulse }

    /// Processor seconds in 60 from which on the limit (48, read in other apps' reports) is the
    /// likely reason: the last pulse is up to a second old, and iOS measures over its own minute.
    static let processorSeconds = 40.0
    /// Free memory below which the memory is the likely reason, in MB.
    static let freeMB = 150.0
    /// The runner ends a running Jarvis and opens it at once: the last pulse is then this young.
    static let reopenedWithin: TimeInterval = 10

    /// - `beat`: the last pulse of the process that ended.
    /// - `now`: when the new one started; `uptimeMs` on the clock the pulse uses.
    /// - `byRunner`: the runner opened the new one.
    /// - `counted`: what iOS counted since the test began, less what earlier steps account for.
    init(beat: PhoneTestBeat?, stepStartedAt: Date?, now: Date, uptimeMs: UInt64, byRunner: Bool, counted: PhoneTestExitCounts?) {
        bySystem = counted.flatMap(Self.cause(in:))
        guard let beat else {
            byPulse = .unknown
            return
        }
        afterSeconds = stepStartedAt.map { PhoneTestValue.rounded(max(0, beat.date.timeIntervalSince($0))) }
        processor60 = beat.processor60
        freeMB = beat.freeMB
        if uptimeMs < beat.uptimeMs {
            // The clock counts from the iPhone's start.
            byPulse = .restarted
        } else if beat.closing {
            byPulse = .closed
        } else if byRunner, now.timeIntervalSince(beat.date) < Self.reopenedWithin {
            byPulse = .reopened
        } else if beat.behind, beat.processor60 >= Self.processorSeconds {
            byPulse = .processor
        } else if beat.memoryWarning || (beat.freeMB.map { $0 < Self.freeMB } ?? false) {
            byPulse = .memory
        } else {
            byPulse = .unknown
        }
    }

    /// What `counts` says about this end. The reason the pulse names is confirmed when it was
    /// counted; when only another one was, that one is right. Ends that iOS has no part in are
    /// not explained by a count that belongs to another step.
    func counted(in counts: PhoneTestExitCounts) -> Cause? {
        let isNamed = switch byPulse {
        case .processor: counts.processor > 0 || counts.processorReports > 0
        case .memory: counts.memoryLimit > 0 || counts.memoryPressure > 0
        case .hung: counts.hung > 0
        case .crashed: counts.crashed > 0
        case .unknown: false
        case .restarted, .closed, .reopened: false
        }
        if isNamed { return byPulse }
        switch byPulse {
        case .restarted, .closed, .reopened: return nil
        case .processor, .memory, .hung, .crashed, .unknown: return Self.cause(in: counts)
        }
    }

    /// The one reason in `counts`; `nil` when there is none, or more than one.
    static func cause(in counts: PhoneTestExitCounts) -> Cause? {
        var found: [Cause] = []
        if counts.processor > 0 || counts.processorReports > 0 { found.append(.processor) }
        if counts.memoryLimit > 0 || counts.memoryPressure > 0 { found.append(.memory) }
        if counts.hung > 0 { found.append(.hung) }
        if counts.crashed > 0 { found.append(.crashed) }
        return found.count == 1 ? found[0] : nil
    }
}
