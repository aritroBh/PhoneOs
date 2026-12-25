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
    case refused(String)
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
    case ended(workflow: String?, summary: String, succeeded: Bool)

    public func text(phoneLocked: Bool) -> String {
        if phoneLocked {
            return switch self {
            case .notReady(let why): why
            case .refused: "Jarvis could not start it. Unlock the phone and open Jarvis to see why."
            // The same words for both: a locked phone does not tell whether there is one.
            case .unknown, .startsOtherwise: "Jarvis has no such workflow for Siri and Shortcuts, or it is off."
            case .startedBySchedule: "Its schedule has started it already."
            case .running: "Jarvis is working on it."
            case .ended(_, _, succeeded: true): "Jarvis is done."
            case .ended(_, _, succeeded: false): "Jarvis did not finish it. Unlock the phone and open Jarvis to see why."
            }
        }
        return switch self {
        case .refused(let why), .notReady(let why): why
        case .unknown(let key): "There is no workflow \u{201C}\(key)\u{201D} (or it is off)."
        case .startsOtherwise(let workflow): Self.howItStarts(workflow)
        case .startedBySchedule(let name):
            "\u{201C}\(name)\u{201D} was already started by its schedule for this time. Run now on its page in Jarvis starts it again."
        case .running(workflow: nil): "Jarvis is still working on it."
        case .running(let name?): "\(name) is still running in Jarvis."
        case .ended(workflow: nil, let summary, _): summary
        case .ended(let name?, let summary, _): "\(name): \(summary)"
        }
    }

    private static func howItStarts(_ workflow: Workflow) -> String {
        if case .phrase(let phrase) = workflow.trigger {
            return "\u{201C}\(workflow.name)\u{201D} starts with its phrase: \u{201C}\(phrase)\u{201D}. Say or type it on Ask, or tell Siri \u{201C}Ask Jarvis\u{201D}."
        }
        return "\u{201C}\(workflow.name)\u{201D} starts only by hand: tap Run now on its page in Jarvis. "
            + "To start it from Shortcuts, edit it and choose Shortcuts under When."
    }
}
