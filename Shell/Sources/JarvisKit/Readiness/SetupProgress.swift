import Foundation

/// How far the owner is in the first run. Kept with the settings: the runner's first start
/// starts Jarvis anew, and the flow must be where it was.
public struct SetupProgress: Codable, Sendable, Equatable {
    /// The pages of the first run, in order.
    public enum Step: String, Codable, Sendable, CaseIterable, Identifiable {
        /// What Jarvis is and what it never does.
        case welcome
        case runner
        case model
        /// A first real task.
        case tryIt = "try_it"

        public var id: String { rawValue }
        /// 1 for the first page.
        public var number: Int { (Self.allCases.firstIndex(of: self) ?? 0) + 1 }
        var next: Step? { Self.allCases.dropFirst(number).first }
        var previous: Step? { number > 1 ? Self.allCases[number - 2] : nil }
    }

    public enum Phase: String, Codable, Sendable {
        /// Never shown: it comes up by itself.
        case notStarted = "not_started"
        /// On the screen; after a restart of Jarvis it is there again.
        case open
        /// The owner left it; it waits on Ask and in Setup.
        case left
        /// Gone through to the end, or closed on its last page.
        case finished
    }

    public var phase: Phase
    public var step: Step
    /// The owner has refused notifications and wants no card about it on Ask.
    public var leavesNotificationsOff: Bool

    public init(phase: Phase = .notStarted, step: Step = .welcome, leavesNotificationsOff: Bool = false) {
        self.phase = phase
        self.step = step
        self.leavesNotificationsOff = leavesNotificationsOff
    }

    enum CodingKeys: String, CodingKey {
        case phase, step
        case leavesNotificationsOff = "leaves_notifications_off"
    }

    /// The last one is newer than the others: without it the place in the first run still counts.
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        phase = try c.decode(Phase.self, forKey: .phase)
        step = try c.decode(Step.self, forKey: .step)
        leavesNotificationsOff = (try? c.decodeIfPresent(Bool.self, forKey: .leavesNotificationsOff)) ?? false
    }

    /// Whether the flow comes up by itself when Jarvis starts.
    public var opensAtLaunch: Bool { phase == .notStarted || phase == .open }

    /// Whether a page has nothing left to do.
    static func isDone(_ step: Step, _ report: ReadinessReport) -> Bool {
        switch step {
        case .welcome: true
        case .runner: report[.runner]?.state.isReady == true
        case .model: report[.model]?.state.isReady == true && report[.room]?.state.isReady != false
        case .tryIt: false
        }
    }

    /// The page to go on with after the flow was left: the one it was left on, or the next one
    /// that still has something to do.
    func resumed(_ report: ReadinessReport) -> Step {
        guard phase != .notStarted else { return step }
        var at = step
        while Self.isDone(at, report), let next = at.next { at = next }
        return at
    }
}
