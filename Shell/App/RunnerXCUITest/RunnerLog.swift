import Foundation
import os

/// What the runner says in the system's log: kinds of events only, never a key, a tree, typed
/// text or an address. On a Mac: Console, the iPhone on the left, search for "JarvisRunner:".
/// `NSLog` would not do: since iOS 26 the log shows "<private>" for everything it writes.
enum RunnerLog {
    private static let log = Logger(subsystem: "JarvisRunner", category: "runner")

    static func say(_ text: String) {
        log.notice("JarvisRunner: \(text, privacy: .public)")
        #if targetEnvironment(simulator)
        keep(text)
        #endif
    }

    #if targetEnvironment(simulator)
    /// scripts/runner-alone-sim.sh names a file of the Mac and reads the same lines there. After an
    /// hour of UI tests the log of a simulator had not one line of a runner that was at work
    /// (iOS 26.5, run 51719784390).
    private static func keep(_ text: String) {
        guard let path = ProcessInfo.processInfo.environment["JARVIS_RUNNER_SAYS"] else { return }
        let file = open(path, O_WRONLY | O_APPEND | O_CREAT, 0o644)
        guard file >= 0 else { return }
        defer { close(file) }
        let clock = ISO8601DateFormatter()
        clock.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let line = "\(clock.string(from: Date())) [\(getpid())] JarvisRunner: \(text)\n"
        // One write for the whole line: several threads speak here.
        _ = line.withCString { write(file, $0, strlen($0)) }
    }
    #endif
}
