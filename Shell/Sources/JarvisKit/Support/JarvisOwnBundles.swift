import Foundation

/// Jarvis's own bundle ids, the exact list the core treats as Jarvis's own app
/// (`SessionConfig.agentBundleIds`: no first-use question, its screen hidden unless the run
/// drives it, no party to a step, a place between a question and the asked app).
///
/// Twenty-fifth review: the core matches these ids exactly (case-sensitive); it applies no
/// prefix or suffix rule to other apps' ids, so a third-party `dev.jarvis.app.evil` is just
/// another app. The list is built here, in one place, from facts of the running package
/// (`JarvisBundleFacts`): the id the system reports for this very process, the id it was built
/// with and the team that signed it. `JarvisBundleIds` turns them into the ids of Jarvis's
/// other own apps, the runner apps Xcode builds around the test bundles.
///
/// Not listed, because they are never the app in front: the `.xctest` bundles themselves
/// (loaded into those runner apps), and an app extension (`<app>.activity`), which the system
/// draws inside its own process.
public enum JarvisOwnBundles {
    /// The Jarvis app's own id first, then its runner apps. When the running id is not one
    /// `JarvisBundleIds` knows, only the running id itself: a runner whose id cannot be worked
    /// out is treated like any other app (its first use asks). No running id gives an empty
    /// list (no app is Jarvis's own).
    public static func ids(_ facts: JarvisBundleFacts) -> [String] {
        guard !facts.running.isEmpty else { return [] }
        guard let own = JarvisBundleIds(facts, runningAs: .app) else { return [facts.running] }
        return [own.app, own.runner, own.uiTests]
    }

    /// The same list for a package that runs under the id it was built with. An empty `main`
    /// gives an empty list.
    public static func ids(main: String) -> [String] {
        ids(JarvisBundleFacts(running: main, built: main, team: nil))
    }
}
