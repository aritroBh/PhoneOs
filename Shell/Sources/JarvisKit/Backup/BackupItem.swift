import JarvisCore

/// A skill, a workflow or a learned routine of a file, as the preview lists it. Its texts are
/// the file's: they are cleaned here (`BackupText.oneLine`) and shown as data. Only when they
/// are drawn: a file may hold thousands of long ones, and a touch on a switch draws the list
/// anew.
public struct BackupItem: Sendable, Equatable, Identifiable {
    /// Its place in the list. (Ids of a file are nothing to rely on.)
    public let id: Int
    public let fate: BackupFate
    private let rawName: String
    private let rawLines: [String]

    init(id: Int, name: String, lines: [String], fate: BackupFate) {
        self.id = id
        self.fate = fate
        rawName = name
        rawLines = lines
    }

    public var name: String { BackupText.oneLine(rawName, most: 120) }

    /// How it starts, where it works and what it does.
    public var lines: [String] { rawLines.map { BackupText.paragraphs($0, most: 8_000) }.filter { !$0.isEmpty } }
}

/// `appName` gives the name this phone knows an app by, else its bundle id.
extension BackupPreview {
    public func skillItems(appName: (String) -> String) -> [BackupItem] {
        skills.enumerated().map { index, line in
            BackupItem(id: index, name: line.skill.name, lines: line.skill.words(appName: appName), fate: line.fate)
        }
    }

    /// `trigger` and `step` say in words how a workflow starts and what a step does.
    public func workflowItems(trigger: (Trigger) -> String, step: (Step) -> String) -> [BackupItem] {
        workflows.enumerated().map { index, line in
            BackupItem(id: index, name: line.workflow.name, lines: line.workflow.words(trigger: trigger, step: step), fate: line.fate)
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

extension Skill {
    /// How it starts, where it works and what it does: raw, as they are stored.
    func words(appName: (String) -> String) -> [String] {
        let phrases = triggers.map { "\u{201C}\($0)\u{201D}" }.joined(separator: ", ")
        let apps = self.apps.map(appName).joined(separator: ", ")
        // "Only in" one app does not stand alone when the skill may do more than that.
        let reach = [apps.isEmpty ? "" : (confineToApps ? "Only in \(apps)" : "In \(apps)"),
                     tools.isEmpty ? "" : "may use: \(toolsLine)"].filter { !$0.isEmpty }.joined(separator: ", and ")
        return [
            phrases.isEmpty ? "Starts with Run now only" : "When you say \(phrases)",
            reach.prefix(1).uppercased() + reach.dropFirst(),
            summary, instructions,
        ]
    }

    /// The app actions a skill may use, as its own page and the preview of a backup say it.
    public var toolsLine: String {
        if !tools.isEmpty { return tools.joined(separator: ", ") }
        return confineToApps ? "Only those of these apps" : "All that your rules allow"
    }
}

extension Workflow {
    /// How it starts and its steps: raw, as they are stored.
    func words(trigger: (Trigger) -> String, step: (Step) -> String) -> [String] {
        [trigger(self.trigger)] + steps.enumerated().map { "\($0 + 1). \(step($1))" }
    }
}
