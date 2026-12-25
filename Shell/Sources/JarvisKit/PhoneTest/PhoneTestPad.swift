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
        /// Ninety views inside each other, with a word on some of them (`levelText`).
        case deep
    }

    /// How many views the deep page has inside each other. Test runners were reported to fail on
    /// a page past the 62nd level.
    public nonisolated static let levels = 90
    /// The levels that say how deep they are.
    public nonisolated static let namedLevels = [30, 60, 90]
    /// What stands on level `number`.
    public nonisolated static func levelText(_ number: Int) -> String { "Level \(number)" }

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
    /// An alert of Jarvis's own.
    public enum Alert: Sendable, Equatable {
        case none
        /// It comes up by itself after so long, as one does in the middle of a touch: the view
        /// waits and then says `alertComes`.
        case coming(after: Duration)
        /// It goes when the test takes it away; nobody has to answer it.
        case up
    }

    public private(set) var alert = Alert.none
    /// Somebody pressed one of its buttons.
    private(set) var alertWasAnswered = false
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

    /// The view: the alert is due.
    public func alertComes() {
        guard case .coming = alert else { return }
        alert = .up
        onChange?()
    }

    /// The view: a button of the alert was pressed.
    public func alertAnswered() {
        guard alert == .up else { return }
        alertWasAnswered = true
        alert = .none
        onChange?()
    }

    func bringAlert(after: Duration) {
        (alert, alertWasAnswered) = (.coming(after: after), false)
        onChange?()
    }

    func hideAlert() {
        alert = .none
        onChange?()
    }

    func show(_ mode: Mode) {
        touches = []
        alert = .none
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
