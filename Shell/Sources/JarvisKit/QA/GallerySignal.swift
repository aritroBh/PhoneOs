import Foundation

/// What the screen gallery's test (`ScreenGalleryUITests`) and the app under it say to each other.
/// They are two processes; the signals are Darwin notifications, which reach every process of the
/// simulator and carry nothing but their name. With them one walk pictures a screen in every look
/// without starting the app again, and goes down a long page without a drag: starting the app
/// takes 10 to 20 seconds on GitHub's Macs, a drag two, a signal a tenth of one.
///
/// The app listens only when it was started with `-jarvis-gallery`, in playground mode.
public enum GallerySignal: String, CaseIterable, Sendable {
    // From the test: show the screen in this look …
    case normal = "look.normal"
    case largestText = "look.largest-text"
    case boldContrast = "look.bold-contrast"
    // … and scroll what is in front, to its top or a page on.
    case top = "page.top"
    case next = "page.next"

    // From the app, one of these for each of the above.
    case done = "app.done"
    /// There was nothing left to scroll.
    case end = "app.end"

    public static let requests: [GallerySignal] = [.normal, .largestText, .boldContrast, .top, .next]
    public static let answers: [GallerySignal] = [.done, .end]

    /// The notification's name.
    public var name: String { "dev.jarvis.gallery.\(rawValue)" }

    public init?(name: String) {
        guard let signal = Self.allCases.first(where: { $0.name == name }) else { return nil }
        self = signal
    }

    #if canImport(Darwin)
    public func post() {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(name as CFString), nil, nil, true)
    }

    /// Who hears the signals in this process.
    @MainActor private static var heard: (@MainActor (GallerySignal) -> Void)?

    /// Calls `heard` for each of `signals`, on the main thread, until the process ends. Once.
    @MainActor
    public static func listen(for signals: [GallerySignal], _ heard: @escaping @MainActor (GallerySignal) -> Void) {
        guard Self.heard == nil else { return }
        Self.heard = heard
        for signal in signals { observe(signal.name) }
    }

    /// Not on the main actor, like the system that calls back: on which thread is its own affair.
    private static func observe(_ name: String) {
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, name, _, _ in
            guard let name, let signal = GallerySignal(name: name.rawValue as String) else { return }
            Task { @MainActor in GallerySignal.heard?(signal) }
        }, name as CFString, nil, .deliverImmediately)
    }
    #endif
}
