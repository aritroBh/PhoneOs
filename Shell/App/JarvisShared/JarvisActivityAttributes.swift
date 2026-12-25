import ActivityKit
import Foundation

// Compiled into the app and into the extension that draws the Live Activity: iOS carries the
// state from one to the other as data, and both sides must read it the same way. The extension
// does not link JarvisKit (it would carry the whole Rust core), so this is the plain form of
// JarvisKit's `RunActivityState`, which decides what is in it.

/// The Live Activity of one run. Everything in here can be read on the locked phone: there is
/// no field for the task's words, a question, screen text or an answer, and none may be added.
struct JarvisActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        enum Phase: String, Codable, Hashable {
            case working, resting, cooling, needsOK, needsUnlock, needsYou, done, stopped, failed
        }

        var phase: Phase
        /// 0 while there is no step to show.
        var step: Int
        var maxSteps: Int
        /// Only with the owner's setting.
        var appName: String?
    }

    /// Names the run, so an old activity's Stop never stops another one. A random id.
    var run: String
    /// iOS counts from here by itself: the one thing that stays true without a word from Jarvis.
    var startedAt: Date

    /// The activity of the phone test, which shows a number to see whether updates arrive
    /// (docs/PHONE-TEST.md). JarvisKit has the same name as `PhoneTestRunner.activityRun`.
    var isPhoneTest: Bool { run == "phone-test" }
}
