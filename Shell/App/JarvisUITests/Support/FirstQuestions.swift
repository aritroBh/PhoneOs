import XCTest
import JarvisKit

/// What iOS and its apps ask when they are opened for the first time: permissions and welcome
/// pages. No owner's phone shows them any more. On a new simulator they came up in the middle of
/// the tasks with a real model, or lay over the Home Screen before one began (run 51685546007:
/// 5 of 12 failures).
@MainActor
enum FirstQuestions {
    /// iOS's alerts are refused, like by somebody who does not care; one without a no is
    /// confirmed. With Apple's apostrophe and with a plain one.
    private static let onAlerts = ["Don’t Allow", "Don't Allow", "Not Now", "Later", "Cancel", "OK", "Continue"]
    /// A welcome page is left, by its button and never by a guess: Reminders shows the button only
    /// after a while ("In progress").
    private static let onPages = ["Continue", "Get Started", "Not Now"]
    private static let welcome = NSPredicate(format: "label BEGINSWITH 'Welcome to ' OR label BEGINSWITH 'What’s New in '")

    /// The words of iOS's alert that is up.
    static var alert: String? {
        let alert = XCUIApplication(bundleIdentifier: TopLayer.springBoard).alerts.firstMatch
        return alert.exists ? alert.label : nil
    }

    /// Answers iOS's alerts and the welcome pages of `app` until nothing has come up for `quiet`
    /// seconds, for a minute and a half at most. Returns what it answered, and what it could not.
    static func answer(in app: XCUIApplication? = nil, quiet: TimeInterval) async -> [String] {
        var answered: [String] = []
        let deadline = Date().addingTimeInterval(90)
        var last = Date()
        while Date().timeIntervalSince(last) < quiet {
            if let one = pressOne(app) {
                answered.append(one)
                last = Date()
            } else if let page = app?.staticTexts.matching(welcome).firstMatch, page.exists {
                last = Date()
            }
            if Date() > deadline {
                answered.append("something still stands there after a minute and a half")
                break
            }
            try? await Task.sleep(for: .milliseconds(500))
        }
        return answered
    }

    /// Before a task: the alerts that something opened earlier has left behind are answered.
    /// Returns the words of one that does not go away; the task has not begun then.
    static func clearTheWay() async -> String? {
        _ = await answer(quiet: 2)
        return alert
    }

    private static func pressOne(_ app: XCUIApplication?) -> String? {
        let alert = XCUIApplication(bundleIdentifier: TopLayer.springBoard).alerts.firstMatch
        if alert.exists {
            let words = alert.label
            guard let name = onAlerts.first(where: { alert.buttons[$0].firstMatch.exists }) else { return nil }
            XCTestHabits.withoutIdleWait { alert.buttons[name].firstMatch.tap() }
            return "\(words) \(name)"
        }
        guard let button = app?.buttons.matching(NSPredicate(format: "label IN %@", onPages)).firstMatch,
              button.exists, button.isHittable else { return nil }
        let name = button.label
        XCTestHabits.withoutIdleWait { button.tap() }
        return "its welcome page: \(name)"
    }
}
