import JarvisKit

/// What the main screens of the app read of its model while they are drawn (`Shell/App/Jarvis`,
/// `JarvisApp.swift` and `Views`). Parts that are views of their own count for themselves.
@MainActor
func mainScreens(_ m: AppModel) -> [Redraws.Screen] {
    [
        ("Root", {
            _ = (m.setup.isFirstRunOpen, m.setup.refusedStarts, m.setupPage, m.askOpenings)
            _ = (m.skillChoice, m.covers, m.awayPhase, m.prompt)
        }),
        ("Ask", { _ = (m.settingsProblem, m.settingsNeedReview, m.setupError, m.suggestions, m.voiceTranscript, m.isRunning) }),
        ("Ask's status", { _ = (m.live.status, m.isStarting) }),
        ("Ask's field", { _ = (m.voiceAvailable, m.voicePhase, m.isRunning, m.askWantsKeyboard, m.unstartedText) }),
        ("Ask's cards", { _ = (m.storageProblems, m.setAsideNotices, m.setup.notice) }),
        ("Skills", { _ = (m.skillList, m.skillIssues, m.appDirectory) }),
        ("Workflows", { _ = (m.workflowList, m.workflowIssues, m.missedRuns, m.setupError, m.showingWorkflowRun) }),
        ("Apps", {
            _ = (m.settings, m.appDirectory, m.connectionsDetail, m.chosenModelName)
            _ = (m.runnerStatus, m.modelStatus, m.runnerReadiness)
        }),
        ("Control", {
            _ = (m.settings, m.remoteDevices, m.notificationAccess)
            _ = (m.chosenModelName, m.connectionsDetail, m.setup.shortSummary)
        }),
        ("Control's listening line", { _ = (m.settings, m.voiceListening, m.voiceTrial, m.voiceCanTry) }),
        ("Activity", { _ = (m.activity, m.memory, m.promotableFlows, m.learnedNames) }),
        ("Run", { _ = (m.live, m.viewerTimeline, m.lastSkill, m.prompt) }),
    ]
}
