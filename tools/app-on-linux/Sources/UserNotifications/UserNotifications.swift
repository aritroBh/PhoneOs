// Stands in for what the app model uses of UserNotifications.
public protocol UNUserNotificationCenterDelegate: AnyObject {}

@MainActor public final class UNUserNotificationCenter {
    private static let one = UNUserNotificationCenter()
    public static func current() -> UNUserNotificationCenter { one }
    public weak var delegate: (any UNUserNotificationCenterDelegate)?
}
