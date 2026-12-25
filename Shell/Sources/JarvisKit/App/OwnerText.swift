import Foundation

/// Small texts the screens share, so the same thing reads the same everywhere.
public enum OwnerText {
    /// "1 step", "4 steps".
    public static func steps(_ count: Int) -> String { "\(count) \(count == 1 ? "step" : "steps")" }

    /// "Done once", "Done 4 times".
    public static func done(times: Int) -> String { times == 1 ? "Done once" : "Done \(times) times" }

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

    /// The steps a task took, as the owner saw them. The core also counts the model's last word, that
    /// the task is done: a list of two steps then stood under "3 steps". A task that Jarvis
    /// repeats from memory ends without that word.
    public static func stepsTaken(_ steps: Int, succeeded: Bool, modelCalls: Int) -> Int {
        succeeded && modelCalls > 0 ? max(0, steps - 1) : steps
    }

    /// "Done · Settings · 2 steps". A line that is too long breaks after a dot, not before it.
    public static func line(_ parts: [String]) -> String { parts.joined(separator: "\u{00A0}· ") }

    /// What a kind of control is called on a screen for the owner; the model reads the names of
    /// the accessibility tree.
    public static func control(_ role: String) -> String {
        switch role {
        case "Cell": "Row"
        case "StaticText": "Text"
        case "TextField", "TextView": "Text field"
        case "SecureTextField": "Password field"
        case "SearchField": "Search field"
        case "Image": "Picture"
        case "NavigationBar": "Title bar"
        case "TabBar": "Tabs"
        default: role
        }
    }

    /// The Live view's caption. A tool in use is said by what it does, not by its name in the
    /// core ("Using calendar_add").
    public static func caption(_ text: String) -> String {
        let using = "Using "
        guard text.hasPrefix(using), let step = ToolWording.step(String(text.dropFirst(using.count))) else { return text }
        return step
    }
}
