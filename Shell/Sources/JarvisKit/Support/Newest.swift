/// Which of several readings that overlap may be shown: one that was begun earlier and took
/// longer knows less than what is on the screen already, and showing it would take away a task
/// that ended meanwhile.
public struct Newest: Sendable {
    private var begun = 0
    private var shown = 0

    public init() {}

    /// A reading begins: its number.
    public mutating func begin() -> Int {
        begun += 1
        return begun
    }

    /// Reading `number` has ended: whether to show it.
    public mutating func shows(_ number: Int) -> Bool {
        guard number > shown else { return false }
        shown = number
        return true
    }

    /// Whether what is on the screen is still reading `number`'s.
    public func isShown(_ number: Int) -> Bool { shown == number }
}
