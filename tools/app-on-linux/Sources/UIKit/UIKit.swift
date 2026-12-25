// Stands in for what the app model uses of UIKit: a phone that is unlocked, with Jarvis in front.
@_exported import Foundation

@MainActor public final class UIScreen { public var brightness: CGFloat = 1 }
@MainActor public class UIScene {}
@MainActor public final class UIWindowScene: UIScene { public var screen = UIScreen() }

public struct UIBackgroundTaskIdentifier: Sendable {}

@MainActor public final class UIApplication {
    public enum State { case active, inactive, background }

    public static let shared = UIApplication()
    public var applicationState = State.active
    public var isProtectedDataAvailable = true
    public var isIdleTimerDisabled = false
    public var connectedScenes: [UIScene] = []

    public func open(_ url: URL, completionHandler: ((Bool) -> Void)? = nil) { completionHandler?(false) }
    public func open(_ url: URL) async -> Bool { false }
    public func beginBackgroundTask(withName name: String?) -> UIBackgroundTaskIdentifier { UIBackgroundTaskIdentifier() }
    public func endBackgroundTask(_ task: UIBackgroundTaskIdentifier) {}

    nonisolated public static let openSettingsURLString = "app-settings:"
    nonisolated public static let openNotificationSettingsURLString = "app-settings:notifications"
    nonisolated public static let didReceiveMemoryWarningNotification = Notification.Name("memoryWarning")
    nonisolated public static let didEnterBackgroundNotification = Notification.Name("didEnterBackground")
    nonisolated public static let willEnterForegroundNotification = Notification.Name("willEnterForeground")
    nonisolated public static let didBecomeActiveNotification = Notification.Name("didBecomeActive")
    nonisolated public static let willResignActiveNotification = Notification.Name("willResignActive")
    nonisolated public static let willTerminateNotification = Notification.Name("willTerminate")
    nonisolated public static let protectedDataDidBecomeAvailableNotification = Notification.Name("protectedDataAvailable")
    nonisolated public static let protectedDataWillBecomeUnavailableNotification = Notification.Name("protectedDataUnavailable")
}

@MainActor public final class UIDevice {
    public static let current = UIDevice()
    public var name = "iPhone"
    public var isProximityMonitoringEnabled = false
}

@MainActor public class UITextField {
    nonisolated public static let textDidEndEditingNotification = Notification.Name("textDidEndEditing")
}
