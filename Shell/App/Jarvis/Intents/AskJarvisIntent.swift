import AppIntents
import SwiftUI

/// "Ask Jarvis": runs a task and returns its summary. Opens the app, because the run view
/// and the confirmation sheets live there (a risky step must be approved on screen). Without a
/// summary (refused, failed, or not done yet) it is an error (`ExternalAnswer.isProblem`).
struct AskJarvisIntent: AppIntent {
    static let title: LocalizedStringResource = "Ask Jarvis"
    static let openAppWhenRun: Bool = true

    @Parameter(title: "Task", requestValueDialog: "What should Jarvis do?")
    var task: String

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        let reply = await AppModel.shared.runAndWait(task)
        if reply.isProblem { throw NoResult(words: reply.dialog) }
        return .result(value: reply.value, dialog: "\(reply.dialog)")
    }
}

/// An action of a shortcut ends here without a result. The shortcut shows the words, Siri says
/// them, and no later action takes them for an answer.
struct NoResult: Error, CustomLocalizedStringResourceConvertible {
    let words: String
    var localizedStringResource: LocalizedStringResource { "\(words)" }
}

/// Siri, Shortcuts and the Action Button. Phrases cannot carry a free-text parameter, so
/// Siri asks for the task.
struct JarvisShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: AskJarvisIntent(),
            phrases: [
                "Ask \(.applicationName)",
                "Ask \(.applicationName) to do something",
                "Give \(.applicationName) a task",
            ],
            shortTitle: "Ask Jarvis",
            // A literal: App Shortcut metadata is read at build time (same symbol as JarvisIcon.ask).
            systemImageName: "message"
        )
        AppShortcut(
            intent: RunJarvisWorkflowIntent(),
            phrases: ["Run a \(.applicationName) workflow"],
            shortTitle: "Run workflow",
            // A literal: read at build time (same symbol as JarvisIcon.workflows).
            systemImageName: "arrow.triangle.branch"
        )
    }
}
