import AppIntents
import Foundation

// What the Live Activity's button, the controls and the Lock Screen widget do. The types are in
// both targets because iOS wants to know them in both; the work is done in the app's process
// only, so the extension compiles empty bodies (JARVIS_ACTIVITY_EXTENSION, Shell/project.yml).

/// Stop on the Live Activity. iOS runs a `LiveActivityIntent` in the app's process, starting it
/// when it was closed (then nothing runs any more, and the activity left behind is removed).
///
/// It stops and nothing else: no button on the lock screen approves or answers anything.
struct StopRunIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Stop Jarvis"
    /// Not offered in Shortcuts: it needs the id of a run.
    static let isDiscoverable: Bool = false
    /// Stopping is the safe direction: no Face ID for it. (On a locked phone iOS may still ask
    /// for an unlock before it runs a button; that is its rule, not a choice here.)
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed
    /// The app in front stays in front: Jarvis is not opened to be stopped.
    static let supportedModes: IntentModes = .background

    @Parameter(title: "Run")
    var run: String

    init() {}

    init(run: String) {
        self.run = run
    }

    func perform() async throws -> some IntentResult {
        #if !JARVIS_ACTIVITY_EXTENSION
        await AppModel.shared.stopFromLiveActivity(run: run)
        #endif
        return .result()
    }
}

/// How Ask opens from outside the app. The raw values are JarvisKit's `AskEntry`.
enum AskTarget: String, AppEnum {
    case type
    case talk

    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Ask Jarvis"
    static let caseDisplayRepresentations: [AskTarget: DisplayRepresentation] = [
        .type: "Type",
        .talk: "Talk",
    ]
}

/// Opens Jarvis on Ask (the controls). iOS brings the app to the front for an `OpenIntent`.
struct OpenAskIntent: OpenIntent {
    static let title: LocalizedStringResource = "Ask Jarvis"
    /// "Ask Jarvis" for Shortcuts and Siri is `AskJarvisIntent`, which takes the task.
    static let isDiscoverable: Bool = false

    @Parameter(title: "How")
    var target: AskTarget

    init() {}

    init(_ target: AskTarget) {
        self.target = target
    }

    @MainActor
    func perform() async throws -> some IntentResult {
        #if !JARVIS_ACTIVITY_EXTENSION
        AppModel.shared.openAsk(target)
        #endif
        return .result()
    }
}
