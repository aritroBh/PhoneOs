import Foundation

/// How a run ended, said to the person holding this phone.
///
/// The core writes its closing sentences for the record and for paired devices, where "the
/// owner" is somebody else; here that is "you". Only those sentences are reworded, each by its
/// fixed beginning (`cores`): what the model wrote, and words from a screen inside a sentence,
/// stay exactly as they are. Where the core masked something private, "(hidden)" stands.
extension OwnerText {
    public static func outcome(_ summary: String, appName: (String) -> String = { $0 }) -> String {
        if summary == hiddenText { return "The answer named a password, a code or a number like that, so Jarvis did not keep it." }
        return masked(reworded(summary, appName: appName))
    }

    private static func reworded(_ summary: String, appName: (String) -> String) -> String {
        if let known = whole[summary] { return known }
        // A workflow's result; "Done" stands above it already.
        if let result = after(summary, "Done. "), !result.isEmpty { return result }
        if let steps = middle(of: summary, "Step budget used up (", " steps).") {
            return "Jarvis took \(steps) steps, the most for one task, and was not finished."
        }
        if let tries = middle(of: summary, "Gave up after ", " failed actions in a row.") {
            return "Jarvis gave up: \(tries) steps in a row did not work."
        }
        if let app = middle(of: summary, "Stopped: ", " is on the deny list, so Jarvis will not operate it.") {
            return "Stopped: Jarvis never works in \(appName(app))."
        }
        if let kind = middle(of: summary, "Blocked: the owner already declined a ", " action.") {
            return "Stopped: Jarvis was about to ask again for something you had declined (\(kind.replacingOccurrences(of: "-", with: " ")))."
        }
        if let rest = after(summary, "Blocked: the owner ") { return "Stopped: you \(rest)" }
        if let rest = after(summary, "Not done: the owner declined ") { return "Not done: you declined \(jarvisSaid(rest))" }
        if summary.hasPrefix("Not confirmed: ") { return jarvisSaid(summary) }
        if let why = after(summary, "Model error: ") { return "The language model did not answer: \(why)" }
        if let why = after(summary, "The model's reply could not be understood: ") {
            return "Jarvis could not use what its language model answered: \(why)"
        }
        if let what = middle(of: summary, "Stuck: ", " warnings."), let end = what.range(of: " was chosen again after ") {
            return "Jarvis got stuck: it kept choosing the same step (\(what[..<end.lowerBound]))."
        }
        if let what = middle(of: summary, "Stuck: the same ", "."), what.contains(" steps were chosen again after "),
           let steps = what.range(of: " warnings: ") {
            return "Jarvis got stuck: it went round in circles (\(what[steps.upperBound...]))."
        }
        return workflowOutcome(summary, appName: appName) ?? summary
    }

    /// The core's sentences that are reworded as a whole.
    static let whole = [
        "Cancelled by the owner.": "You stopped it.",
        "Time budget used up.": "Jarvis ran out of time for this task.",
        "The agent gave up.": "Jarvis gave up.",
        "Gave up: a notification stayed on the screen and was in the way.":
            "Jarvis gave up: a notification stayed on the screen and was in the way. Swipe it away, then run the task again.",
        "Stuck: the same action kept being chosen on an unchanged screen.": "Jarvis got stuck: it kept choosing the same step, and nothing changed.",
        "Stuck: the same steps kept leading back to the same screen.": "Jarvis got stuck: it went round in circles.",
        "Done (saved routine).": "Done, the way Jarvis had learned it.",
        "The core did not finish after Cancel.": "You stopped it. Jarvis could not say how far it got.",
        "No outcome.": "The task ended without a result.",
        "The workflow is disabled.": "The workflow is switched off.",
    ]

    /// How the core begins the other sentences that are reworded. `OutcomeTextTests` checks
    /// that the core still writes them.
    static let cores = [
        "Done. ", "Step budget used up (", "Gave up after ", " is on the deny list, so Jarvis will not operate it.",
        "Blocked: the owner already declined a ", "Not done: the owner declined ", "Not confirmed: ", "(The agent said: ",
        "Model error: ", "The model's reply could not be understood: ", " was chosen again after ", " steps were chosen again after ",
        "Stopped at step ", " did not hold.",
        ": the question was not answered.",
        "the last step succeeded", "the last result mentions ", "the owner said yes", "was blocked", "was cancelled", "was interrupted",
    ]

    /// A workflow's sentences: the step, then why, which is a run's own closing sentence.
    private static func workflowOutcome(_ summary: String, appName: (String) -> String) -> String? {
        if let stopped = middle(of: summary, "Stopped at step ", " did not hold."), let colon = stopped.range(of: ": ") {
            let step = stopped[..<colon.lowerBound]
            let condition = stopped[colon.upperBound...].trimmingCharacters(in: CharacterSet(charactersIn: "\""))
            let why = switch condition {
            case "the last step succeeded": "the step before it did not work"
            case "the owner said yes": "you did not say yes"
            default: after(condition, "the last result mentions ").map { "the result did not mention “\($0)”" } ?? "\(condition) did not hold"
            }
            return "Stopped at step \(step): \(why)."
        }
        if let step = middle(of: summary, "Stopped at step ", ": the question was not answered."), Int(step) != nil {
            return "Stopped at step \(step): nobody answered the question."
        }
        guard let rest = after(summary, "Step "), let space = rest.firstIndex(of: " "), Int(rest[..<space]) != nil else { return nil }
        let step = rest[..<space]
        for (core, words) in [("failed", "did not work"), ("was blocked", "was stopped"), ("was cancelled", "was stopped"),
                              ("was interrupted", "could not go on")] {
            guard let why = after(String(rest[rest.index(after: space)...]), core + ": ") else { continue }
            // The core puts its full stop after a sentence that has one already.
            let sentence = why.hasSuffix("..") ? String(why.dropLast()) : why
            return "Step \(step) \(words): \(reworded(sentence, appName: appName))"
        }
        return nil
    }

    private static func jarvisSaid(_ text: String) -> String {
        text.replacingOccurrences(of: "(The agent said: ", with: "(Jarvis said: ")
    }

    private static func after(_ text: String, _ start: String) -> String? {
        text.hasPrefix(start) ? String(text.dropFirst(start.count)) : nil
    }

    private static func middle(of text: String, _ start: String, _ end: String) -> String? {
        guard text.hasPrefix(start), text.hasSuffix(end), text.count >= start.count + end.count else { return nil }
        return String(text.dropFirst(start.count).dropLast(end.count))
    }
}
