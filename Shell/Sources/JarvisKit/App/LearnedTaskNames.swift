import JarvisCore

/// What Activity calls the tasks Jarvis has learned. A learned routine carries only the core's
/// key, which is normalised ("disable wifi"); to the owner it is the task they asked for.
public enum LearnedTaskNames {
    /// A name for each of `routines`, by its id: the newest task of `history` (newest first) that
    /// it does, else the skill it became, else its key. `tasks`: task text to routine id
    /// (`PromotableTasks`).
    public static func make(_ routines: [MemorySnapshot.LearnedFlow], tasks: [String: String], history: [TaskRecord],
                            skills: [Skill]) -> [String: String] {
        var names: [String: String] = [:]
        for record in history {
            if let id = tasks[record.task], names[id] == nil { names[id] = record.task }
        }
        let skillNames = Dictionary(skills.flatMap { skill in skill.flowKeys.map { ($0, skill.name) } }, uniquingKeysWith: { first, _ in first })
        for routine in routines where names[routine.id] == nil {
            names[routine.id] = skillNames[routine.intentKey] ?? routine.intentKey
        }
        return names
    }
}
