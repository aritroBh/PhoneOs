import Foundation
import JarvisCore

/// How the runner touches: numbers that others measured on real iPhones and simulators
/// (docs/research/iphone/xcuitest-speed.md), because XCTest's own touch is too short and its
/// drag lets the page run on.
public enum Touching {
    /// Seconds a tap stays down. XCTest's tap stays for 0.067 s, and some switches miss that;
    /// 0.2 s registered 25 of 25 times. A long press begins at 0.5 s.
    public static let tap = 0.2

    /// Seconds the finger is down before a drag starts to move. Short, or it lifts a row.
    public static let grip = 0.05

    /// Seconds the finger rests at the end of a drag before it leaves. A finger that leaves
    /// while it moves throws the page, which then ran on by 112 to 714 points; with a rest ten
    /// drags out of ten stopped where the finger did. Sideways it leaves at once: a page that is
    /// pulled less than half way turns only when it is thrown.
    public static func rest(from: Point, to: Point) -> Double {
        abs(to.y - from.y) >= abs(to.x - from.x) ? 0.2 : 0
    }
}

/// An app that was closed shows its first page before it takes touches: 1.5 s after its start
/// none of three taps did anything, from 2.8 s on all of twelve did
/// (docs/research/iphone/what-it-means.md, section 2, "Runner").
public struct FreshApp: Sendable, Equatable {
    public static let pause: Duration = .milliseconds(2_800)

    private var app = ""
    private var sinceMs: UInt64 = 0

    public init() {}

    /// `app`, which was closed, is in front since `nowMs`.
    public mutating func opened(_ app: String, nowMs: UInt64) {
        self.app = app
        sinceMs = nowMs
    }

    /// How long a command for `app` has to wait. Only one that needs the app: Home, opening an
    /// app and a pause do not.
    public func wait(before command: RunnerCommand, in app: String, nowMs: UInt64) -> Duration {
        guard app == self.app, BannerGate.synthesizesEvent(command) else { return .zero }
        let past = nowMs &- min(nowMs, sinceMs)
        let pause = Self.pause.wholeMilliseconds
        return past < pause ? .milliseconds(Int64(pause - past)) : .zero
    }
}
