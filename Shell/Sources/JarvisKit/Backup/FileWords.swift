import JarvisCore

/// The words of a skill or a workflow that a backup file brought. The owner sees them before it is
/// switched on for the first time, whether they made the file themselves or got it from somebody:
/// from then on Jarvis takes them for the owner's own, and what it types from them it types
/// unasked (`SkillLibrary.adopt`, `WorkflowLibrary.adopt`). Until then the core does not
/// (`Skill.fromFile`).
///
/// Shown as data and cleaned when they are drawn, as `BackupItem`.
public struct FileWords: Sendable, Equatable, Identifiable {
    public enum Kind: Sendable, Equatable { case skill, workflow }

    /// The entry's id in its library.
    public let id: String
    public let kind: Kind
    private let rawName: String
    private let rawLines: [String]

    /// `nil` for one that is the owner's already. `appName` as in `BackupPreview.skillItems`.
    public init?(_ skill: Skill, appName: (String) -> String) {
        guard skill.fromFile else { return nil }
        (id, kind, rawName, rawLines) = (skill.id, .skill, skill.name, skill.words(appName: appName))
    }

    /// `trigger` and `step` as in `BackupPreview.workflowItems`.
    public init?(_ workflow: Workflow, trigger: (Trigger) -> String, step: (Step) -> String) {
        guard workflow.fromFile else { return nil }
        (id, kind, rawName, rawLines) = (workflow.id, .workflow, workflow.name, workflow.words(trigger: trigger, step: step))
    }

    public var question: String { "Switch on \u{201C}\(BackupText.oneLine(rawName, most: 120))\u{201D}?" }

    /// How it starts, where it works and what it does, whole.
    public var lines: [String] { rawLines.map { BackupText.paragraphs($0, most: 8_000) }.filter { !$0.isEmpty } }
}
