import AppIntents
import SwiftUI

/// "Run Jarvis workflow": for Shortcuts automations (time of day, arriving, leaving,
/// connecting a charger), which iOS can start when Jarvis could not. The parameter is the
/// workflow's word for Shortcuts, or the name of one that has a schedule or such a word; one that
/// starts by hand or with a phrase is refused (`WorkflowLibrary.find`).
///
/// It runs without opening Jarvis, except for a workflow with a task in it: that one drives other
/// apps, and iOS keeps Jarvis running behind them only when it was in front before
/// (`ExternalDesk.needsFront`). A step that needs you (a confirmation, a question) waits on the
/// phone with a notification. Returns the outcome in one line, or that it is still running when it
/// takes longer than the time iOS gives an intent; a start that was refused and a run that failed
/// are errors (`ExternalAnswer.isProblem`).
struct RunJarvisWorkflowIntent: AppIntent {
    static let title: LocalizedStringResource = "Run Jarvis workflow"
    static let description: IntentDescription? = IntentDescription("Runs one of your Jarvis workflows, for example from a Shortcuts automation.")
    /// Behind, and to the front when `perform` asks for it.
    static let supportedModes: IntentModes = [.background, .foreground(.dynamic)]

    @Parameter(title: "Workflow", description: "The workflow's word for Shortcuts, or the name of a workflow with a schedule.",
               requestValueDialog: "Which workflow?")
    var workflow: String

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        let model = AppModel.shared
        // iOS may ask the owner first. After a "no" it throws, and nothing has been started.
        if model.workflowNeedsFront(workflow), systemContext.currentMode.canContinueInForeground {
            try await continueInForeground("Jarvis has to be open to work on your phone. Open it now?", alwaysConfirm: false)
        }
        let reply = await model.runExternal(workflow)
        if reply.isProblem { throw NoResult(words: reply.dialog) }
        return .result(value: reply.value, dialog: "\(reply.dialog)")
    }
}
