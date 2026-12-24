import AlarmKit
import AppIntents
import Foundation

// Compiled into the app and into the extension: the app starts a timer, iOS counts it down and
// hands it to the extension to draw (JarvisActivity/TimerLiveActivity.swift).

/// Marks Jarvis's timers for iOS. It carries nothing along: the countdown can be read on the
/// locked phone, and what a timer is for is shown only when it rings.
struct JarvisTimer: AlarmMetadata {}

/// Cancel on a timer's countdown. iOS runs a `LiveActivityIntent` in the app's process and starts
/// it for that when it was closed.
struct CancelTimerIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Cancel the timer"
    /// Not offered in Shortcuts: it needs the id of a timer.
    static let isDiscoverable: Bool = false
    /// As the timers of Clock: no Face ID to cancel one.
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed
    static let supportedModes: IntentModes = .background

    @Parameter(title: "Timer")
    var timer: String

    init() {}

    init(timer: UUID) {
        self.timer = timer.uuidString
    }

    func perform() async throws -> some IntentResult {
        #if !JARVIS_ACTIVITY_EXTENSION
        // Jarvis's own list drops it the next time it is read (`AlarmTools`).
        if let id = UUID(uuidString: timer) { try? AlarmManager.shared.cancel(id: id) }
        #endif
        return .result()
    }
}
