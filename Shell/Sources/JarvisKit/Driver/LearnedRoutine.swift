import Foundation

/// Whether a run taught Jarvis something, read from the memory before and after it. The
/// core does not say so: a task that was not the owner's own words, that used an app action,
/// asked a question or tapped a bare point ends as a success and teaches nothing.
enum LearnedRoutine {
    /// Whether `after`, the memory as a run left it, holds a routine that was recorded in that
    /// run, which began with `before`.
    ///
    /// The core gives a recorded routine one success and no failure (`Recorder::finish`), also
    /// when it takes the place of an older one. One that was only repeated has its counts
    /// raised, and one that the run never touched is the same as before.
    static func wasRecorded(from before: String, to after: String) -> Bool {
        let old = routines(in: before)
        return routines(in: after).contains { routine in
            routine["successes"]?.numberValue == 1 && (routine["failures"]?.numberValue ?? 0) == 0
                && routine["retired"]?.boolValue != true && !old.contains(routine)
        }
    }

    private static func routines(in memoryJSON: String) -> [JSONValue] {
        guard !memoryJSON.isEmpty, let root = try? JSONValue(parsing: memoryJSON) else { return [] }
        return root["flows"]?["flows"]?.arrayValue ?? []
    }
}
