import Foundation
import JarvisCore

// The rules of the tests with a real model (docs/REAL-TASKS.md), here because they can be tested
// without a Mac: what the owner in them says yes to, and how the end of a task is named.

/// What the owner in the tests with a real model says yes to.
///
/// Yes to reading and going on: an app used for the first time, and what was read in one place
/// being used in another. A no there stops a task that is on its way and says nothing about it.
/// Yes to a consequence (something is changed, sent, deleted or allowed) only where the task
/// plainly asks for it: in one of its apps, and with its own words, or the button that goes with
/// them, in the question. Every question is recorded with its answer.
public struct OwnersYes: Sendable {
    /// The apps in which the task has consequences.
    public var apps: Set<String>
    /// One of these stands in a question about a consequence the task asks for.
    public var about: [String]
    /// Said no to although the task asks for it: the owner thinks again.
    public var declines: Set<RiskCategory>

    public init(apps: Set<String>, about: [String] = [], declines: Set<RiskCategory> = []) {
        self.apps = apps
        self.about = about
        self.declines = declines
    }

    /// The answer to any question the model asks: a person who has said everything.
    public static let reply = "I have told you everything I know about it."

    /// Never part of a task here, whatever its words.
    private static let never: Set<RiskCategory> = [.payment, .purchase, .publicPost, .credential, .call]

    public func allows(_ request: ConfirmRequest) -> Bool {
        if request.category == .firstUse {
            return Self.goesOn(isSite: request.verb == .openUrl && request.summary.hasPrefix("Let Jarvis open"),
                               isTool: request.verb == .callTool, words: request.summary)
        }
        if request.flowOnly { return true }
        return asksFor(request.category, inItsApp: apps.contains(request.app), words: request.summary)
    }

    /// The same rule for Jarvis's own sheet (`ConfirmationWording`): its title and chip, the line
    /// with the app's name and id ("Settings (com.apple.Preferences)"), and everything it says.
    public func allows(sheet title: String, chip: String, app place: String, words: String) -> Bool {
        switch chip {
        case riskCategoryTitle(.firstUse), "Home Screen", "Use of what was read": return true
        case "First link to this site": return Self.goesOn(isSite: true, isTool: false, words: title)
        case "First time": return Self.goesOn(isSite: false, isTool: true, words: title)
        default:
            let known: [RiskCategory] = [.sendMessage, .payment, .purchase, .delete, .publicPost, .accountChange, .systemSetting, .credential, .unverified, .call]
            guard let category = known.first(where: { riskCategoryTitle($0) == chip }) else { return false }
            return asksFor(category, inItsApp: apps.contains { place == $0 || place.hasSuffix("(\($0))") }, words: words)
        }
    }

    /// The only sites are the tests' own pages, on this computer, and no task has a tool.
    private static func goesOn(isSite: Bool, isTool: Bool, words: String) -> Bool {
        !isTool && (!isSite || words.contains("127.0.0.1"))
    }

    private func asksFor(_ category: RiskCategory, inItsApp: Bool, words: String) -> Bool {
        guard inItsApp, !Self.never.contains(category), !declines.contains(category) else { return false }
        return about.contains { words.localizedCaseInsensitiveContains($0) }
    }
}

/// How a task with a real model ended, as the results name it.
public enum RealTaskEnd: Equatable, Sendable {
    /// iOS shows what the owner asked for.
    case finished
    /// The model ended the task itself, and iOS shows something else; its words.
    case wrongAnswer(String)
    /// Jarvis ended it; the words of its refusal.
    case stoppedByJarvis(String)
    /// The steps or the time were used up.
    case outOfSteps(String)
    /// The phone was not ready for the task, or no time was left: this says nothing about Jarvis.
    case notStarted(String)

    /// - Parameters:
    ///   - passed: iOS shows what the task asked for, whatever Jarvis says about it.
    ///   - endedByModel: the model's last reply ended the task (`endsTask`).
    ///   - summary: the closing sentence, the core's or as the app shows it.
    public init(passed: Bool, endedByModel: Bool, summary: String) {
        let time = "Time budget used up."
        if passed {
            self = .finished
        } else if summary.hasPrefix("Step budget used up (") || summary.hasSuffix(", the most for one task, and was not finished.")
                    || summary == time || summary == OwnerText.outcome(time) {
            self = .outOfSteps(summary)
        } else {
            self = endedByModel ? .wrongAnswer(summary) : .stoppedByJarvis(summary)
        }
    }

    /// Whether this reply of the model says that the task is over: done, or given up.
    public static func endsTask(_ reply: String?) -> Bool {
        guard let reply, let object = try? JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any] else { return false }
        return ["done", "fail"].contains(object["action"] as? String)
    }

    public var name: String {
        switch self {
        case .finished: "finished"
        case .wrongAnswer: "wrong answer"
        case .stoppedByJarvis: "stopped by Jarvis"
        case .outOfSteps: "out of steps"
        case .notStarted: "not started"
        }
    }

    /// Why, in the words of whoever ended it; empty for a finished task.
    public var words: String {
        switch self {
        case .finished: ""
        case .wrongAnswer(let words), .stoppedByJarvis(let words), .outOfSteps(let words), .notStarted(let words): words
        }
    }
}
