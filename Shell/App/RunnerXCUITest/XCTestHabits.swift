import Foundation
import ObjectiveC
import Synchronization
import XCTest

/// Two things Apple's test framework does by itself and must not do for Jarvis: it answers
/// alerts, and it waits: for an app to be idle, and 30 s for the answer to a question about an
/// element. Neither has a public switch.
///
/// **Private API**, in the runner and the simulator's tests only (never in the app). Nothing is
/// linked: every method is looked up by name, and its types are compared with those written down
/// here. When one is missing or looks different, nothing is changed, XCTest does as it always
/// did, and `missing` says so.
@MainActor
enum XCTestHabits {
    /// What could not be switched off in this version of XCTest, for the notes of a look.
    private(set) static var missing: [String] = []

    static func note(_ what: String) {
        if !missing.contains(what) { missing.append(what) }
    }

    // MARK: - Alerts

    /// XCTest answers an alert that is in the way of a touch: "if they have a cancel button or a
    /// default button" (Apple, WWDC 2020, session 10220). An alert that comes up between
    /// Jarvis's last check and its touch would be answered without the owner. With this switch
    /// it stays, and the next look finds it. It also ends the 15 s for which XCTest holds a
    /// touch while a notification banner is up.
    static func leaveAlertsAlone(_ app: XCUIApplication) {
        let name = "doesNotHandleUIInterruptions"
        guard app.responds(to: NSSelectorFromString(name)),
              app.responds(to: NSSelectorFromString("setDoesNotHandleUIInterruptions:")) else {
            return note("XCTest may answer an alert by itself")
        }
        app.setValue(true, forKey: name)
        if (app.value(forKey: name) as? NSNumber)?.boolValue != true { note("XCTest may answer an alert by itself") }
    }

    // MARK: - Waiting for idle

    /// Whether the runner is at work. Everybody else in this process (the simulator's tests)
    /// keeps the waits.
    private nonisolated static let off = Mutex(false)

    /// So long a question about an element may take while the runner is at work (`exists`, for
    /// one). Well under the time Jarvis waits for a look or a command.
    #if targetEnvironment(simulator)
    // XCTest's own numbers: a simulator on a busy Mac is slow, and each time limit that runs out
    // is a failure of the test.
    static let answer = 30.0
    static let opening = 60.0
    #else
    static let answer = 10.0
    /// So long XCTest may wait for an app to open.
    static let opening = 6.0
    #endif
    private static let limits = [
        (PrivateCalls.limit("_XCTXPCRequestTimeout", "_XCTSetXPCRequestTimeout"), answer, "a question about an element can take 30 s"),
        (PrivateCalls.limit("_XCTApplicationStateTimeout", "_XCTSetApplicationStateTimeout"), opening, "opening an app can take 60 s"),
    ]

    /// Runs `work` without XCTest's wait for an app to be idle. It comes before and after every
    /// event and before every question, for up to a minute: a tap with the keyboard up took 26 s
    /// with it and 1.4 s without (docs/research/iphone/what-it-means.md, 1.5), and one that
    /// waited there when Jarvis gave up still landed. The runner waits for a still screen itself
    /// (`StillScreen`). A question about an element of an app that hangs ends after `answer`, and
    /// XCTest's own wait for an app to open after `opening`.
    static func withoutIdleWait<T>(_ work: () throws -> T) rethrows -> T {
        if !replaced { note("XCTest waits for apps to be idle") }
        for (limit, _, without) in limits where limit == nil { note(without) }
        let before = off.withLock { o -> Bool in
            defer { o = true }
            return o
        }
        var restore: [() -> Void] = []
        if !before {
            for case (let limit?, let seconds, _) in limits {
                let usual = limit.read()
                limit.set(seconds)
                restore.append { limit.set(usual) }
            }
        }
        defer {
            restore.forEach { $0() }
            off.withLock { $0 = before }
        }
        return try work()
    }

    private typealias Wait1 = @convention(c) (AnyObject, Selector, Bool) -> Void
    private typealias Wait2 = @convention(c) (AnyObject, Selector, Bool, Bool) -> Void
    private typealias Wait3 = @convention(c) (AnyObject, Selector, Bool, Bool, Bool) -> Void

    /// Puts the question for `off` in front of each form of the wait this XCTest has. They call
    /// one another, in no order that is written down, so all are replaced. Once per process.
    /// Outside the main actor, because nothing says on which thread XCTest waits.
    private nonisolated static let replaced: Bool = {
        guard let process = NSClassFromString("XCUIApplicationProcess") else { return false }
        let forms = [
            replace(process, "waitForQuiescenceIncludingAnimationsIdle:", types: "v@:B") { selector, original in
                let call = unsafeBitCast(original, to: Wait1.self)
                let block: @convention(block) (AnyObject, Bool) -> Void = { this, a in
                    if !off.withLock({ $0 }) { call(this, selector, a) }
                }
                return imp_implementationWithBlock(block)
            },
            replace(process, "waitForQuiescenceIncludingAnimationsIdle:isPreEvent:", types: "v@:BB") { selector, original in
                let call = unsafeBitCast(original, to: Wait2.self)
                let block: @convention(block) (AnyObject, Bool, Bool) -> Void = { this, a, b in
                    if !off.withLock({ $0 }) { call(this, selector, a, b) }
                }
                return imp_implementationWithBlock(block)
            },
            replace(process, "waitForQuiescenceIncludingAnimationsIdle:usingActivity:isPreEvent:", types: "v@:BBB") { selector, original in
                let call = unsafeBitCast(original, to: Wait3.self)
                let block: @convention(block) (AnyObject, Bool, Bool, Bool) -> Void = { this, a, b, c in
                    if !off.withLock({ $0 }) { call(this, selector, a, b, c) }
                }
                return imp_implementationWithBlock(block)
            },
        ]
        return forms.contains(true)
    }()

    /// Gives the method `name` of `type` a new implementation, made from the old one. `false`
    /// when there is no such method or its types are others.
    private nonisolated static func replace(_ type: AnyClass, _ name: String, types: String, _ made: (Selector, IMP) -> IMP) -> Bool {
        let selector = NSSelectorFromString(name)
        guard let method = class_getInstanceMethod(type, selector),
              let encoding = method_getTypeEncoding(method),
              // The digits are offsets on the stack and differ between processors.
              String(cString: encoding).filter({ !$0.isNumber }) == types else { return false }
        method_setImplementation(method, made(selector, method_getImplementation(method)))
        return true
    }
}
