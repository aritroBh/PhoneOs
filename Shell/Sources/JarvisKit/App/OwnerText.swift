import Foundation

/// Small texts the screens share, so the same thing reads the same everywhere.
public enum OwnerText {
    /// "1 step", "4 steps".
    public static func steps(_ count: Int) -> String { "\(count) \(count == 1 ? "step" : "steps")" }

    /// "4 seconds", "1 minute", "2 min 23 s": how long something took. Under a second is "1 second".
    public static func duration(ms: Int) -> String {
        let seconds = max(1, Int((Double(max(0, ms)) / 1_000).rounded()))
        guard seconds >= 60 else { return seconds == 1 ? "1 second" : "\(seconds) seconds" }
        let (minutes, rest) = (seconds / 60, seconds % 60)
        guard rest > 0 else { return minutes == 1 ? "1 minute" : "\(minutes) minutes" }
        return "\(minutes) min \(rest) s"
    }

    /// "2 steps · 4 seconds".
    public static func stepsAndTime(steps count: Int, ms: Int) -> String { "\(steps(count)) · \(duration(ms: ms))" }

    /// The Live view's caption. A tool in use is said by what it does, not by its name in the
    /// core ("Using calendar_add").
    public static func caption(_ text: String) -> String {
        let using = "Using "
        guard text.hasPrefix(using), let step = ToolWording.step(String(text.dropFirst(using.count))) else { return text }
        return step
    }
}
