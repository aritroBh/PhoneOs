import os

/// What the runner says in the system's log: kinds of events only, never a key, a tree, typed
/// text or an address. On a Mac: Console, the iPhone on the left, search for "JarvisRunner:".
/// `NSLog` would not do: since iOS 26 the log shows "<private>" for everything it writes.
enum RunnerLog {
    private static let log = Logger(subsystem: "JarvisRunner", category: "runner")

    /// scripts/runner-alone-sim.sh reads these lines too.
    static func say(_ text: String) {
        log.notice("JarvisRunner: \(text, privacy: .public)")
    }
}
