import Foundation

/// Jarvis's own page that the runner touches and types on. Jarvis sees for itself what arrives
/// there, so nothing about it has to be read off a screen. The view draws it and reports back.
@MainActor
public final class PhoneTestPad {
    public enum Mode: Sendable, Equatable {
        case hidden
        /// A mark at a point of the screen. `moving`: beside something that never stands still.
        case mark(x: Double, y: Double, moving: Bool = false)
        /// A text field.
        case field
    }

    struct Touch: Equatable {
        var x: Double
        var y: Double
        var atMs: UInt64
    }

    public private(set) var mode = Mode.hidden
    public var onChange: (@MainActor () -> Void)?

    /// What stands in the field, written by the view.
    public private(set) var text = ""
    /// Goes up when the view has to empty the field.
    public private(set) var emptied = 0
    /// The field takes the keyboard's input.
    public var isFocused = false
    /// The middle of the field on the screen, once it is laid out.
    public var fieldMiddle: (x: Double, y: Double)?

    private(set) var touches: [Touch] = []
    private let clock: any PhoneTestClock

    init(clock: any PhoneTestClock) {
        self.clock = clock
    }

    /// The view: a touch went down at a point of the screen.
    public func touched(x: Double, y: Double) {
        touches.append(Touch(x: x, y: y, atMs: clock.nowMs()))
    }

    /// The view: the text changed.
    public func typed(_ text: String) {
        guard text != self.text else { return }
        self.text = text
    }

    func show(_ mode: Mode) {
        touches = []
        if mode == .field, self.mode != .field { fieldMiddle = nil }
        self.mode = mode
        onChange?()
    }

    func empty() {
        text = ""
        emptied += 1
        onChange?()
    }

    func forgetTouches() { touches = [] }
}
