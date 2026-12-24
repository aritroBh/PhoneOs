import UIKit

/// What iOS tells an app only through its delegate.
final class JarvisAppDelegate: NSObject, UIApplicationDelegate {
    /// The model downloads have ended while Jarvis was suspended or closed. Jarvis may run
    /// until `completionHandler` is called, then iOS suspends it again.
    func application(_ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
                     completionHandler: @escaping () -> Void) {
        guard identifier == ModelDownloader.sessionName else {
            completionHandler()
            return
        }
        Task { @MainActor in
            await AppModel.shared.modelDownloadsEnded()
            completionHandler()
        }
    }
}
