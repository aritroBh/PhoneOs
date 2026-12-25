import Foundation
import JarvisCore

// How hard a model on this phone may work while Jarvis is behind another app, and what the rest of
// Jarvis has to know of that. The engine carries it out (core/jarvis-llm/src/pace.rs): it rests
// before a piece of its work until that fits every limit it was given.

/// The phone's heat as iOS names it (`ProcessInfo.ThermalState`). The phone test had it first.
public typealias PhoneHeat = PhoneTestHeat

/// Why a model that has something to do computes nothing at the moment.
public enum ModelPause: Sendable, Equatable {
    /// iOS ends an app behind another one that uses the processor for too long at a stretch.
    case processorLimit
    /// The iPhone is hot, so the model works less.
    case heat
}

/// The model of the run that goes on, for whoever keeps that run going behind another app
/// (`BackgroundRunning`).
public protocol RunningModel: Sendable {
    /// `nil` while it computes, and when it has nothing to do.
    var pause: ModelPause? { get }
    /// Jarvis has the microphone open, or no longer.
    func setMicrophoneOpen(_ isOpen: Bool)
    /// No run goes on, and Jarvis is behind another app: the model's memory goes back to iOS.
    func rest()
}

enum ModelPace {
    /// The limits of the app as a whole behind another app, all of them at once.
    ///
    /// - Always the engine's own: 30 seconds of processor time in any 60 (iOS ends an app at 48).
    /// - Hot ("serious"): 20 in any 60. A choice, not measured: on another app's phone replies
    ///   were 21 to 25 % slower from there on, and at the next step iOS may take away the sound
    ///   that keeps Jarvis awake (docs/research/iphone/what-it-means.md, "Heat").
    /// - With the microphone open: 7 in any 15 as well. Older systems ended an app that records at
    ///   60 % over 15 seconds (docs/research/iphone/audio-keepalive.md); "Hey Jarvis" listens
    ///   during a run, and its own work counts too.
    static func limits(heat: PhoneHeat, microphoneIsOpen: Bool) -> [LocalCpuLimit] {
        var limits = [localModelStrictLimit()]
        if heat >= .serious { limits.append(LocalCpuLimit(scope: .app, cpuMs: 20_000, windowMs: 60_000)) }
        if microphoneIsOpen { limits.append(LocalCpuLimit(scope: .app, cpuMs: 7_000, windowMs: 15_000)) }
        return limits
    }
}

/// iOS names the phone's heat critical: no model computes until that is over.
struct TooHot: Error, Equatable {
    static let words = "This iPhone is too hot to run a model now. Let it cool down, then start the task again."
}
