import JarvisCore

/// A skill, a workflow or a learned routine of a file, as the preview lists it. Its texts are
/// the file's: they are cleaned here (`BackupText.oneLine`) and shown as data.
public struct BackupItem: Sendable, Equatable, Identifiable {
    /// Its place in the list. (Ids of a file are nothing to rely on.)
    public let id: Int
    public let name: String
    /// How it starts, where it works and what it does.
    public let lines: [String]
    public let fate: BackupFate

    init(id: Int, name: String, lines: [String], fate: BackupFate) {
        self.id = id
        self.name = BackupText.oneLine(name, most: 120)
        self.lines = lines.map { BackupText.paragraphs($0, most: 8_000) }.filter { !$0.isEmpty }
        self.fate = fate
    }
}

/// `appName` gives the name this phone knows an app by, else its bundle id.
extension BackupPreview {
    public func skillItems(appName: (String) -> String) -> [BackupItem] {
        skills.enumerated().map { index, line in
            let skill = line.skill
            let phrases = skill.triggers.map { "\u{201C}\($0)\u{201D}" }.joined(separator: ", ")
            let apps = skill.apps.map(appName).joined(separator: ", ")
            return BackupItem(id: index, name: skill.name, lines: [
                phrases.isEmpty ? "Starts with Run now only" : "When you say \(phrases)",
                apps.isEmpty ? "" : (skill.confineToApps ? "Only in \(apps)" : "In \(apps)"),
                skill.summary, skill.instructions,
            ], fate: line.fate)
        }
    }

    /// `trigger` and `step` say in words how a workflow starts and what a step does.
    public func workflowItems(trigger: (Trigger) -> String, step: (Step) -> String) -> [BackupItem] {
        workflows.enumerated().map { index, line in
            BackupItem(id: index, name: line.workflow.name,
                       lines: [trigger(line.workflow.trigger)] + line.workflow.steps.enumerated().map { "\($0 + 1). \(step($1))" }, fate: line.fate)
        }
    }

    public func routineItems(appName: (String) -> String) -> [BackupItem] {
        routines.enumerated().map { index, line in
            BackupItem(id: index, name: "\u{201C}\(line.words)\u{201D}",
                       lines: ["In \(appName(line.app))"] + line.steps.enumerated().map { "\($0 + 1). \($1)" }, fate: line.fate)
        }
    }

    /// The name a step's skill has after a restore: the phone's, else the file's.
    public func skillName(_ id: String, onPhone: (String) -> String?) -> String? {
        onPhone(id) ?? skills.first { $0.skill.id == id }?.skill.name
    }
}
