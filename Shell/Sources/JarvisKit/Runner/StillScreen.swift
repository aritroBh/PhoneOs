import Foundation

/// Waits after a command until the screen stands still, so that the next look does not read a
/// page that is sliding in. (A fixed pause was too short for a slow page and too long for a
/// switch, and XCTest's own wait for an app to be idle can take half a minute.)
public struct StillScreen: Sendable, Equatable {
    public enum Outcome: Sendable, Equatable {
        case still
        /// It still moved when the time was over: a film, a map, a page that loads.
        case moving
        /// No picture could be taken.
        case notSeen
    }

    /// Between two pictures.
    public var every: Duration
    /// The screen stands still when nothing has changed for this long. Longer than the gap
    /// between a tap and the first movement it causes.
    public var quiet: Duration
    /// Longest wait.
    public var limit: Duration
    /// The wait when no picture can be taken.
    public var blind: Duration

    public init(every: Duration = .milliseconds(150), quiet: Duration = .milliseconds(600), limit: Duration = .seconds(2),
                blind: Duration = .milliseconds(700)) {
        self.every = every
        self.quiet = quiet
        self.limit = limit
        self.blind = blind
    }

    /// `picture`: the screen now, small. `sleep`: without one it really sleeps. `clock`:
    /// milliseconds that never go back. The pictures are compared and forgotten.
    public func wait(
        picture: @Sendable () async throws -> ScreenThumbnail?,
        sleep: (@Sendable (Duration) async throws -> Void)? = nil,
        clock: @Sendable () -> UInt64 = RunnerUptimeClock.nowMs
    ) async throws -> Outcome {
        let sleep = sleep ?? { try await Task.sleep(for: $0) }
        let began = clock()
        guard var last = try await picture() else {
            try await sleep(blind)
            return .notSeen
        }
        var movedAt = began
        while true {
            try Task.checkCancellation()
            try await sleep(every)
            let now = clock()
            guard let next = try await picture() else { return .notSeen }
            if next.differs(from: last) { movedAt = now }
            last = next
            let after = clock()
            if after &- movedAt >= quiet.wholeMilliseconds { return .still }
            if after &- began >= limit.wholeMilliseconds { return .moving }
        }
    }
}

/// The screen as a few fields of brightness: enough to see that something moves, too little to
/// read anything.
public struct ScreenThumbnail: Sendable, Equatable {
    public static let columns = 32
    public static let rows = 64
    /// This many fields have to change. A blinking cursor changes one or two.
    static let changedFields = 3
    /// By this much of 255: the screen dimming is no movement.
    static let changedBy = 12

    /// Row by row from the top.
    private let fields: [UInt8]

    /// `nil` unless there are exactly `columns` × `rows` fields.
    public init?(fields: [UInt8]) {
        guard fields.count == Self.columns * Self.rows else { return nil }
        self.fields = fields
    }

    public func differs(from other: ScreenThumbnail) -> Bool {
        var changed = 0
        for (a, b) in zip(fields, other.fields) where abs(Int(a) - Int(b)) > Self.changedBy {
            changed += 1
            if changed == Self.changedFields { return true }
        }
        return false
    }
}
