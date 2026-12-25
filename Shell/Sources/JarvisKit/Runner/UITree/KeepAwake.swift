import Foundation

/// When the runner presses a key that means nothing, so that the iPhone does not lock itself
/// while the model computes.
///
/// iOS counts touches and keys as use, and reading the screen is neither: an iPhone set to 30
/// seconds locks while the model thinks. Shift, pressed and let go with no other key, counts and
/// has no effect in any app; one every 10 s kept an iPhone 13 Pro Max with that setting open
/// (docs/research/iphone/what-it-means.md, 1.20). But it hides the keyboard on the screen for
/// about 1.2 s, and a touch in that time misses. So with a keyboard up it comes as late and as
/// seldom as the 30 seconds allow, and the next look or command waits until it is back.
///
/// Only Jarvis's work keeps the phone open. While it waits for the owner the phone may lock.
public struct KeepAwake: Sendable, Equatable {
    /// Between two presses, and after the last touch.
    public static let pause: Duration = .seconds(10)
    /// With a keyboard up: after the last look or command, …
    public static let pauseWithKeyboard: Duration = .seconds(20)
    /// … and between two presses. Jarvis asks every 3 s, so this ends before the 30.
    public static let nextWithKeyboard: Duration = .seconds(25)
    /// So long the keyboard is away after a press, with some time to spare.
    public static let keyboardAway: Duration = .milliseconds(1_500)

    private var touchedMs: UInt64
    private var calledMs: UInt64
    private var pressedMs: UInt64?
    /// Whether the last look saw a keyboard.
    public private(set) var keyboard = false

    public init(nowMs: UInt64) {
        touchedMs = nowMs
        calledMs = nowMs
    }

    /// A look saw a keyboard, or none.
    public mutating func looked(keyboardVisible: Bool, nowMs: UInt64) {
        keyboard = keyboardVisible
        calledMs = nowMs
    }

    /// A touch or a key went out.
    public mutating func touched(nowMs: UInt64) {
        touchedMs = nowMs
        calledMs = nowMs
        pressedMs = nil
    }

    /// Whether the key is due. When it is, it counts as pressed.
    public mutating func isDue(nowMs: UInt64) -> Bool {
        func past(_ ms: UInt64) -> UInt64 { nowMs &- min(nowMs, ms) }
        let last = max(touchedMs, pressedMs ?? 0)
        if keyboard {
            let pressed = pressedMs.map { $0 >= calledMs } ?? false
            guard past(calledMs) >= Self.pauseWithKeyboard.wholeMilliseconds,
                  !pressed || past(last) >= Self.nextWithKeyboard.wholeMilliseconds else { return false }
        } else {
            guard past(last) >= Self.pause.wholeMilliseconds else { return false }
        }
        pressedMs = nowMs
        return true
    }

    /// How long a look or a command has to wait for the keyboard to come back.
    public func wait(nowMs: UInt64) -> Duration {
        guard keyboard, let pressedMs else { return .zero }
        let past = nowMs &- min(nowMs, pressedMs)
        let away = Self.keyboardAway.wholeMilliseconds
        return past < away ? .milliseconds(Int64(away - past)) : .zero
    }
}
