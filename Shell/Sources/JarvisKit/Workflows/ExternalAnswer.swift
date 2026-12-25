import Foundation
import JarvisCore

/// What Siri or a Shortcuts automation is answered when it started a task or a workflow.
///
/// Siri can start a workflow while the phone is locked, and shows and reads the answer on the
/// lock screen, to whoever is there. So on a locked phone the answer says only that something
/// ran and how it went: no name, no word of the task, its result or its question. They are in
/// Jarvis, behind the lock.
public enum ExternalAnswer: Sendable, Equatable {
    /// It did not start: why, in the owner's words.
    case refused(StandingProblem)
    /// Jarvis cannot read its rules or its workflows (yet). The words name nothing of the owner's,
    /// so a locked phone says them too: before the first unlock they are the reason.
    case notReady(String)
    /// No workflow that is on has this key, name or id.
    case unknown(String)
    /// The workflow of that name starts by hand or with its phrase only.
    case startsOtherwise(Workflow)
    /// Its schedule started the workflow for this minute: it does not start twice.
    case startedBySchedule(workflow: String)
    /// It goes on after the time iOS gives an intent (`nil`: a plain task).
    case running(workflow: String?)
    /// `asSet`: a workflow that did not succeed and still went the way its owner set: it ended at
    /// its own "only continue if", or went on after a step that failed.
    case ended(workflow: String?, summary: String, succeeded: Bool, asSet: Bool = false)

    public func text(phoneLocked: Bool) -> String {
        if phoneLocked {
            return switch self {
            case .notReady(let why): why
            case .refused: "Jarvis could not start it. Unlock the phone and open Jarvis to see why."
            // The same words for both: a locked phone does not tell whether there is one.
            case .unknown, .startsOtherwise: "Jarvis has no such workflow for Siri and Shortcuts, or it is off."
            case .startedBySchedule: "Its schedule has started it already."
            case .running: "Jarvis is working on it."
            case .ended(_, _, succeeded: true, _): "Jarvis is done."
            case .ended(_, _, succeeded: false, _): "Jarvis did not finish it. Unlock the phone and open Jarvis to see why."
            }
        }
        return switch self {
        case .refused(let why): why.text
        case .notReady(let why): why
        case .unknown(let key): "There is no workflow \u{201C}\(key)\u{201D} (or it is off)."
        case .startsOtherwise(let workflow): Self.howItStarts(workflow)
        case .startedBySchedule(let name):
            "\u{201C}\(name)\u{201D} was already started by its schedule for this time. Run now on its page in Jarvis starts it again."
        case .running(workflow: nil): "Jarvis is still working on it."
        case .running(let name?): "\(name) is still running in Jarvis."
        case .ended(workflow: nil, let summary, _, _): summary
        case .ended(let name?, let summary, _, _): "\(name): \(summary)"
        }
    }

    /// Whether the action of a shortcut ends with an error in place of a result. The shortcut
    /// stops there: what follows would take the words for an answer ("Send Message" with "Jarvis
    /// is already running a task.").
    public var isProblem: Bool {
        switch self {
        case .refused, .notReady, .unknown, .startsOtherwise: true
        // The workflow has this minute's run: nothing went wrong.
        case .startedBySchedule: false
        // The answer of a task is what its shortcut waits for, and there is none yet. A workflow
        // is there to be started: nearly every one with a task in it takes longer than an intent
        // may, and each of its automations would report a failure.
        case .running(let workflow): workflow == nil
        case .ended(_, _, let succeeded, let asSet): !succeeded && !asSet
        }
    }

    /// What the intent hands back.
    public struct Reply: Sendable, Equatable {
        /// For the next action of the shortcut.
        public let value: String
        /// Said by Siri, and shown by the shortcut; of a problem, the error's words.
        public let dialog: String
        public let isProblem: Bool
    }

    /// `mayReadAnswers`: the owner lets Jarvis read answers aloud, and Jarvis is in front. What
    /// Siri says goes to the room like what Jarvis says (docs/ARCHITECTURE.md, voice, rule 5), and
    /// an answer or the reason of a failure can hold text from the screen. Without it a fixed
    /// sentence stands for them.
    public func reply(phoneLocked: Bool, mayReadAnswers: Bool) -> Reply {
        let text = text(phoneLocked: phoneLocked)
        var dialog = text
        if case .ended(_, _, let succeeded, let asSet) = self, !phoneLocked, !mayReadAnswers {
            dialog = succeeded ? "Done. The answer is in Jarvis."
                : asSet ? "Jarvis is done. How it went is in Jarvis."
                : "Jarvis could not finish it. The reason is in Jarvis."
        }
        return Reply(value: text, dialog: dialog, isProblem: isProblem)
    }

    private static func howItStarts(_ workflow: Workflow) -> String {
        if case .phrase(let phrase) = workflow.trigger {
            return "\u{201C}\(workflow.name)\u{201D} starts with its phrase: \u{201C}\(phrase)\u{201D}. Say or type it on Ask, say it after \u{201C}Hey Jarvis\u{201D}, or tell Siri \u{201C}Ask Jarvis\u{201D}."
        }
        return "\u{201C}\(workflow.name)\u{201D} starts only by hand: tap Run now on its page in Jarvis. "
            + "To start it from Shortcuts, edit it and choose Shortcuts under When."
    }
}
