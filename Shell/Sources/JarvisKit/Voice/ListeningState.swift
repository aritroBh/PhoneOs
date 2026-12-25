import Foundation
import JarvisCore

/// Whether "Hey Jarvis" is heard now, and why not: the line under its switch in Control.
///
/// It is read from what is so, not from what was asked for: the microphone as its hardware says,
/// the core's state, the lock, what iOS allows. Two rules hold in every state. While the microphone
/// is on, and iOS shows the orange dot, it never says that Jarvis does not listen. While it is off,
/// or gives no sound, it never says that Jarvis listens.
public enum ListeningState: Sendable, Equatable {
    /// "Hey Jarvis" is heard.
    case listening
    /// A request is listened for.
    case hearsYou
    /// The task that voice started runs, and "stop" is heard.
    case hearsStop
    /// The microphone is on, and nothing is heard yet, or for a moment.
    case microphoneOn
    /// `again`: Jarvis tries by itself in a moment.
    case notListening(Reason, again: Bool = false)

    public enum Reason: Sendable, Equatable {
        case switchedOff
        /// The phone test keeps it off as long as it runs.
        case phoneTest
        case locked
        /// Another app is in front, and the owner lets Jarvis listen only while it is open.
        case notInFront
        /// A transcript waits for the owner's touch on Start.
        case wordsWait
        case call
        case otherApp
        case otherSound
        /// iOS does not start the audio session, and does not say why.
        case refused
        /// A permission is missing, or this phone cannot do it: the setup's sentence.
        case notAllowed(String)
        /// What went wrong, in the words of whoever reported it.
        case failed(String)
        case notYet

        var text: String {
            switch self {
            case .switchedOff: "Not listening: switched off."
            case .phoneTest: "Not listening while the phone test runs."
            case .locked: "Not listening: the iPhone is locked."
            case .notInFront: "Not listening: Jarvis is not open."
            case .wordsWait: "Not listening while your words wait for Start on Ask."
            case .call: "Not listening: a call has the microphone."
            case .otherApp: "Not listening: another app has the microphone."
            case .otherSound: "Not listening: another app plays sound."
            case .refused: "Not listening: iOS does not give Jarvis the microphone now."
            case .notAllowed(let why), .failed(let why): "Not listening. \(why)"
            case .notYet: "Not listening yet."
            }
        }
    }

    public var text: String {
        switch self {
        case .listening: "Listening for \u{201C}Hey Jarvis\u{201D}."
        case .hearsYou: "Listening to you."
        case .hearsStop: "Listening for \u{201C}Stop\u{201D} while the task runs."
        case .microphoneOn: "The microphone is on. Jarvis listens in a moment."
        case .notListening(let reason, let again): reason.text + (again ? " Jarvis tries again in a moment." : "")
        }
    }

    /// Something the owner says is heard.
    public var hears: Bool {
        switch self {
        case .listening, .hearsYou, .hearsStop: true
        case .microphoneOn, .notListening: false
        }
    }

    /// What it is read from.
    struct Facts {
        /// The owner's switch.
        var isOn = true
        var isPhoneTest = false
        var status: VoiceStatus
        /// `nil`: there is no hardware to ask (a script speaks).
        var microphone: MicrophoneNow?
        var isLocked = false
        /// Another app is in front, and Jarvis may not listen there.
        var isShut = false
        /// A missing permission, or what this phone cannot do.
        var missing: String?
        /// Voice has stopped for good.
        var broken: String?
        /// Why the audio session did not start, and what listened last failed.
        var problem: Reason?
        var isInCall = false
    }

    init(_ f: Facts) {
        let listens = f.status.wakeArmed || f.status.recognizing
        let microphone = f.microphone ?? MicrophoneNow(isOn: listens, hears: listens)
        if listens, microphone.hears {
            self = switch f.status.phase {
            case .listening: .hearsYou
            case .starting, .taskRunning: f.status.wakeArmed ? .listening : .hearsStop
            case .idle, .confirming: .listening
            }
        } else if microphone.isOn {
            self = .microphoneOn
        } else {
            let reason = Self.reason(f)
            // (During a call that would say little: it is tried in vain until it is over.)
            self = .notListening(reason, again: f.status.triesAgain && reason != .call)
        }
    }

    private static func reason(_ f: Facts) -> Reason {
        if !f.isOn { return .switchedOff }
        if f.isPhoneTest { return .phoneTest }
        if let broken = f.broken { return .failed(broken) }
        if let missing = f.missing { return .notAllowed(missing) }
        if f.isLocked { return .locked }
        if f.isShut { return .notInFront }
        if f.isInCall { return .call }
        if let problem = f.problem { return problem }
        if case .confirming = f.status.phase { return .wordsWait }
        // Something took the microphone, and has not given it back.
        return f.status.interrupted || f.status.needsOwner ? .otherApp : .notYet
    }
}

/// "Try it": the owner says "Hey Jarvis" and sees whether it was heard. Nothing starts.
public struct WakeWordTrial: Sendable, Equatable {
    /// It goes on. Afterwards what came of it stands there until the owner leaves or tries again.
    public internal(set) var isOn = true
    /// How often the phrase was heard.
    public internal(set) var times = 0
    /// The last time clearly. When not, Jarvis would look for the words in the sound first.
    public internal(set) var wasClear = false

    /// What it says beside `state`. Nobody is asked to speak while nothing listens: that says why.
    public func line(beside state: ListeningState) -> String? {
        isOn && times == 0 && !state.hears ? nil : text
    }

    /// The same for VoiceOver, whose voice Jarvis would hear saying the phrase.
    public var announcement: String {
        isOn && times == 0 ? "Say the two words now. Nothing starts while you try it." : text
    }

    public var text: String {
        if times == 0 {
            return isOn ? "Say \u{201C}Hey Jarvis\u{201D}. Nothing starts while you try it."
                : "Jarvis did not hear it. Come closer, or say it a little louder."
        }
        let clearly = wasClear ? "clearly." : "but not clearly. Come closer, or say it a little slower."
        return times == 1 ? "Heard you, \(clearly)" : "Heard you \(times) times, the last time \(wasClear ? "clearly." : "not clearly.")"
    }
}
