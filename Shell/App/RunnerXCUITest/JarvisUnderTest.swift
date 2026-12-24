import Foundation
import JarvisKit

/// Which installation of Jarvis this test bundle belongs to. The bundle runs inside the app
/// Xcode built around it (`Bundle.main`: the id and the signature the system sees) and carries
/// the id Jarvis was built with; the ids of the app and its runners follow from the two
/// (`JarvisBundleIds`), so nothing here names an id.
enum JarvisUnderTest {
    /// Only to find the bundle this code is in.
    private final class Anchor {}

    static let facts = JarvisBundleFacts(app: .main, builtIdIn: Bundle(for: Anchor.self))

    /// `nil` when this runner app has an id that neither way of signing explains. The code is
    /// shared by both test bundles, so both endings are tried; each is an exact comparison.
    static let ids = JarvisBundleIds(facts, runningAs: .runner) ?? JarvisBundleIds(facts, runningAs: .uiTests)
}
