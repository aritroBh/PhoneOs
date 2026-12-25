import Foundation
import JarvisCore

// The IO voice needs, one port per piece of hardware or OS service. Every decision (what a
// transcript means, what is said, when a task starts) is the core's (`JarvisVoice`); these
// only listen, speak and report. The app's adapters live in `App/Jarvis/Platform/
// VoiceAdapters.swift`; tests use the fakes in `Tests/JarvisKitTests/Support/VoiceFakes.swift`.
//
// Every recognition and every arming carries an id chosen by `VoiceService`; events report
// it, so a late result of a recognition that was stopped is never taken for the next one.

/// What one recognition reports. Recognisers differ after a pause: the text may hold everything
/// since the start, or begin anew. The core puts it together (`docs/ARCHITECTURE.md`, *What one
/// recognition hears*).
public enum SpeechRecognitionEvent: Sendable, Equatable {
    /// The words so far.
    case partial(id: UInt64, text: String)
    /// The last result, empty at times; the recognition has ended.
    case final(id: UInt64, text: String)
    /// The recognition failed (or speech recognition is unavailable); it has ended.
    case failed(id: UInt64, reason: String)
}

/// The speech recogniser. The app's adapter is `SFSpeechRecognizer` with on-device
/// recognition required (`requiresOnDeviceRecognition = true`): where that is not available,
/// voice is unavailable; it never falls back to server recognition.
public protocol SpeechRecognizing: Sendable {
    /// Whether on-device recognition can run here at all (language supported, the device
    /// can, not refused by the owner). Asking for permission happens on the first `start`.
    func isAvailable() async -> Bool
    /// The same, with what stands in the way (nothing is asked). The default knows of nothing
    /// but `isAvailable`.
    func readiness() async -> VoiceReadiness
    /// Brings up iOS's questions about the microphone and speech recognition if it has not
    /// asked them yet, and returns when they are answered (whatever the answer).
    func prepare() async
    /// Every recognition's events, in order (one stream for the port's lifetime).
    func events() -> AsyncStream<SpeechRecognitionEvent>
    /// Starts recognition `id` (it ends with `.final` or `.failed`). It hears what is said from
    /// now on. Only right after `WakeWordEvent.detected` it is given sound from before: from the
    /// end of the phrase on, or with the phrase when the engine was not sure of it. Words of
    /// another moment would be taken for new ones.
    func start(id: UInt64) async
    /// Ends the audio of recognition `id` and delivers its final result (push to talk
    /// released).
    func finish(id: UInt64) async
    /// Cancels recognition `id`: no more events from it.
    func stop(id: UInt64) async
}

extension SpeechRecognizing {
    public func readiness() async -> VoiceReadiness { await isAvailable() ? .ready : .notOnThisPhone }
    public func prepare() async {}
}

/// What the wake word reports.
public enum WakeWordEvent: Sendable, Equatable {
    /// The keyword engine heard the phrase (no text). `sure`: it can be believed alone;
    /// otherwise the core waits until the recogniser finds the phrase in the same sound.
    case detected(id: UInt64, sure: Bool)
    /// The fallback: the recogniser's transcript stream while armed. The core reads the wake
    /// phrase from it.
    case partial(id: UInt64, text: String)
    case final(id: UInt64, text: String)
    /// Listening failed; it is no longer armed.
    case failed(id: UInt64, reason: String)
}

/// The wake word. In the app it is the core's keyword engine (`KeywordWakeWord`), with the
/// recogniser's own transcripts as the fallback.
public protocol WakeWordDetecting: Sendable {
    func events() -> AsyncStream<WakeWordEvent>
    /// Starts listening as arming `id` (continuous: it keeps listening across utterances).
    func arm(id: UInt64) async
    /// Stops listening.
    func disarm(id: UInt64) async
    /// Another app is in front, for as long as the owner uses it: only what costs little may
    /// listen there. The default makes no difference.
    func setBehindAnotherApp(_ yes: Bool)
}

extension WakeWordDetecting {
    public func setBehindAnotherApp(_ yes: Bool) {}
}

/// The cue sounds.
public enum VoiceCueSound: Sendable, Equatable {
    case listening
    case ended
}

/// The speech synthesiser. The app's adapter is `AVSpeechSynthesizer`.
public protocol SpeechSynthesizing: Sendable {
    /// Ids of utterances that ended (finished or stopped), in order.
    func events() -> AsyncStream<UInt64>
    /// Queues `text` as utterance `id` (returns at once; the end arrives on `events`).
    func speak(_ text: String, id: UInt64) async
    /// Stops everything queued or being said (each reports its end).
    func stopSpeaking() async
    func playCue(_ cue: VoiceCueSound) async
}

/// What the audio session reports.
public enum AudioSessionEvent: Sendable, Equatable {
    /// A phone call, Siri or an alarm took the audio.
    case interruptionBegan
    /// It ended; `shouldResume` is the system's hint.
    case interruptionEnded(shouldResume: Bool)
    /// The route changed in a way that should stop speech (headphones unplugged).
    case routeChanged
}

extension VoiceSettings {
    /// The wake word goes on behind other apps: it is on, and so is the owner's setting for it.
    public var listensBehindOtherApps: Bool { wakeWord && listenInBackground }
}

/// What voice needs the audio session for.
public enum VoiceAudioUse: Sendable, Equatable {
    /// The microphone (and speech with it).
    case listening
    /// The same with other apps' sound going on: the owner lets Jarvis listen while other apps
    /// are used. iOS lets the microphone go on behind another app only when it was started in
    /// front, so with that setting this is the use in front already.
    case listeningBesideOthers
    /// Speech only: allowed also while another app is in front, where iOS refuses a session
    /// that would stop other apps' sound.
    case speaking
}

/// The audio session as voice sees it. In the app it is `CoordinatedVoiceAudio`: voice shares
/// the session with what keeps Jarvis awake (`AudioSessionCoordinator`).
public protocol AudioSessionControlling: Sendable {
    func events() -> AsyncStream<AudioSessionEvent>
    func activate() async throws
    /// Activates it for `use`; called again when speech goes over into listening. The
    /// default makes no difference between the two.
    func activate(for use: VoiceAudioUse) async throws
    func deactivate() async
    /// Whether another app plays sound now, which activating the session for listening stops.
    func isOtherAudioPlaying() async -> Bool
}

extension AudioSessionControlling {
    public func activate(for use: VoiceAudioUse) async throws { try await activate() }
    public func isOtherAudioPlaying() async -> Bool { false }
}

/// The ports together.
public struct VoicePorts: Sendable {
    public var recognizer: any SpeechRecognizing
    public var synthesizer: any SpeechSynthesizing
    public var wakeWord: any WakeWordDetecting
    public var audio: any AudioSessionControlling
    /// The hardware behind the recogniser and the wake word; `nil` where there is none (a script
    /// speaks for them).
    public var microphone: (any MicrophoneHolding)?
    /// Whether the phone is in a call, which then has the microphone.
    public var isInCall: @MainActor @Sendable () -> Bool

    public init(recognizer: any SpeechRecognizing, synthesizer: any SpeechSynthesizing,
                wakeWord: any WakeWordDetecting, audio: any AudioSessionControlling,
                microphone: (any MicrophoneHolding)? = nil,
                isInCall: @escaping @MainActor @Sendable () -> Bool = { false }) {
        self.recognizer = recognizer
        self.synthesizer = synthesizer
        self.wakeWord = wakeWord
        self.audio = audio
        self.microphone = microphone
        self.isInCall = isInCall
    }
}
