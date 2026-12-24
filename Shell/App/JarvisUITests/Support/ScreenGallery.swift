import XCTest

/// One picture of the gallery and the way to it (see `GalleryScreens`).
struct GalleryScreen {
    var name: String
    /// Launch arguments of a fresh start; `nil` goes on from the screen before.
    var arguments: [String]?
    /// A long screen: pictured page by page.
    var pages: Bool
    var steps: [GalleryStep]

    static func start(_ name: String, with arguments: [String] = [], pages: Bool = false, _ steps: GalleryStep...) -> GalleryScreen {
        GalleryScreen(name: name, arguments: arguments, pages: pages, steps: steps)
    }

    static func then(_ name: String, pages: Bool = false, _ steps: GalleryStep...) -> GalleryScreen {
        GalleryScreen(name: name, arguments: nil, pages: pages, steps: steps)
    }
}

/// What a finger does on the way to a screen. The names are accessibility identifiers.
enum GalleryStep {
    /// The tab with this title.
    case tab(String)
    case tap(String)
    /// The first element whose identifier starts with this (rows named by an id made up at run time).
    case tapFirst(String)
    case turnOn(String)
    case turnOff(String)
    /// Touches a switch that does not have to go on.
    case tapSwitch(String)
    case type(String, into: String)
    /// The back button.
    case back
    /// The navigation bar's button with this title (its identifier does not always arrive there).
    case bar(String)
    /// Until the element is there.
    case wait(String)
    /// Until the control is there and can be used (Approve cannot for a moment).
    case ready(String)
    /// Until the element is there, then scrolls to it.
    case show(String)
    /// Until something with this name is there (system alerts and dialogs take no identifiers).
    case waitName(String)
    /// Until the element is there and its label contains the text.
    case waitText(String, contains: String)
    /// Until the element is gone.
    case gone(String)
}

/// A way the phone is set up, and the arguments that set it.
struct GalleryLook {
    var name: String
    var arguments: [String]

    static let normal = GalleryLook(name: "normal", arguments: [])
    static let largestText = GalleryLook(name: "largest-text", arguments: [
        "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL",
    ])
    /// The phone's Bold Text and Increase Contrast, set by the app itself (`GalleryStates`).
    static let boldContrast = GalleryLook(name: "bold-contrast", arguments: ["-jarvis-bold-text", "-jarvis-increase-contrast"])
}

/// Walks through a list of screens in one look, taking and checking a picture of each.
@MainActor
final class GalleryWalk {
    /// A step that did not work, in words.
    private struct NotReached: Error { var why: String }

    private let test: XCTestCase
    private let look: GalleryLook
    private let app = XCUIApplication()
    /// How long an element may take to appear: a demo run with 1.5 s a call needs about 15 s to
    /// its end, a pairing over the in-memory transport a few; a slow simulator doubles that.
    private let patience: TimeInterval = 45
    /// Pages of one long screen. Control has about 5 at the normal text size and 15 at the
    /// largest; a screen that never ends stops here.
    private let maxPages = 24

    init(test: XCTestCase, look: GalleryLook) {
        self.test = test
        self.look = look
    }

    func visit(_ screens: [GalleryScreen]) {
        var lost: String?
        for screen in screens {
            if screen.arguments != nil {
                launch(screen)
                lost = nil
            } else if let lost {
                XCTFail("\(screen.name) (\(look.name)) was not pictured: it goes on from \(lost), which was not reached")
                continue
            }
            do {
                for step in screen.steps { try perform(step) }
                try picture(screen)
            } catch {
                lost = screen.name
                fail(screen, (error as? NotReached)?.why ?? String(describing: error))
            }
        }
    }

    /// Goes to the screen with this name, from the launch it starts from, without pictures.
    func open(_ name: String) throws -> XCUIApplication {
        let all = GalleryScreens.all
        guard let target = all.firstIndex(where: { $0.name == name }),
              let start = all[...target].lastIndex(where: { $0.arguments != nil }) else { throw NotReached(why: "there is no screen \(name)") }
        launch(all[start])
        for screen in all[start...target] {
            for step in screen.steps { try perform(step) }
        }
        _ = settledLayout()
        return app
    }

    private func launch(_ screen: GalleryScreen) {
        app.launchArguments = ["-jarvis-playground", "-jarvis-reset", "-jarvis-regular-tabs"] + (screen.arguments ?? []) + look.arguments
        app.launch()
    }

    // MARK: Steps

    private func element(_ identifier: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    private func perform(_ step: GalleryStep) throws {
        switch step {
        case .tab(let title):
            let inBar = app.tabBars.buttons[title]
            let tab = inBar.waitForExistence(timeout: 10) ? inBar : app.buttons[title].firstMatch
            guard tab.waitForExistence(timeout: 5) else { throw NotReached(why: "there is no tab \(title)") }
            tab.tap()
        case .tap(let identifier):
            try tap(element(identifier), identifier)
        case .tapFirst(let prefix):
            let first = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH %@", prefix)).firstMatch
            try tap(first, prefix + "…")
        case .turnOn(let identifier):
            try turn(identifier, to: "1")
        case .turnOff(let identifier):
            try turn(identifier, to: "0")
        case .tapSwitch(let identifier):
            let toggle = app.switches[identifier].firstMatch
            guard toggle.waitForExistence(timeout: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            try bringIntoReach(toggle, identifier)
            // At the row's trailing edge, where the switch itself stands.
            toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        case .type(let text, let identifier):
            let field = element(identifier)
            try tap(field, identifier)
            field.typeText(text)
        case .back:
            let button = app.navigationBars.buttons.element(boundBy: 0)
            guard button.waitForExistence(timeout: 10) else { throw NotReached(why: "there is no back button") }
            button.tap()
        case .bar(let title):
            let button = app.navigationBars.buttons[title].firstMatch
            guard button.waitForExistence(timeout: 10) else { throw NotReached(why: "the bar has no button \(title)") }
            button.tap()
        case .waitName(let name):
            let named = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", name)).firstMatch
            guard named.waitForExistence(timeout: patience) else { throw NotReached(why: "\"\(name)\" did not appear") }
        case .show(let identifier):
            guard element(identifier).waitForExistence(timeout: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            try bringIntoReach(element(identifier), identifier)
        case .wait(let identifier):
            guard element(identifier).waitForExistence(timeout: patience) else { throw NotReached(why: "\(identifier) did not appear") }
        case .ready(let identifier):
            guard element(identifier).waitForExistence(timeout: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            try waitUntilUsable(element(identifier), identifier)
        case .waitText(let identifier, let text):
            let wanted = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", identifier, text)).firstMatch
            guard wanted.waitForExistence(timeout: patience) else { throw NotReached(why: "\(identifier) never said \"\(text)\"") }
        case .gone(let identifier):
            guard element(identifier).waitForNonExistence(timeout: patience) else { throw NotReached(why: "\(identifier) stayed") }
        }
    }

    private func tap(_ element: XCUIElement, _ what: String) throws {
        guard element.waitForExistence(timeout: patience) else { throw NotReached(why: "\(what) did not appear") }
        try bringIntoReach(element, what)
        try waitUntilUsable(element, what)
        element.tap()
    }

    /// Some controls can be used only a moment after they appeared (`strayTapGuard`).
    private func waitUntilUsable(_ element: XCUIElement, _ what: String) throws {
        let deadline = Date().addingTimeInterval(5)
        while !element.isEnabled, Date() < deadline { RunLoop.current.run(until: Date().addingTimeInterval(0.2)) }
        guard element.isEnabled else { throw NotReached(why: "\(what) cannot be used") }
    }

    /// Sets a switch (`"1"` is on).
    private func turn(_ identifier: String, to value: String) throws {
        let toggle = app.switches[identifier].firstMatch
        guard toggle.waitForExistence(timeout: patience) else { throw NotReached(why: "\(identifier) did not appear") }
        try bringIntoReach(toggle, identifier)
        if (toggle.value as? String) != value { toggle.tap() }
        // Some rows only toggle when the switch at their trailing edge is hit.
        if (toggle.value as? String) != value { toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap() }
        guard (toggle.value as? String) == value else { throw NotReached(why: "\(identifier) did not turn \(value == "1" ? "on" : "off")") }
    }

    /// Scrolls towards an element that is off the screen or under a bar, up to a dozen times
    /// (Control at the largest text size is about that many screens long).
    private func bringIntoReach(_ element: XCUIElement, _ what: String) throws {
        // On the screen but not to be touched yet: a sheet is still coming up. (A drag would
        // push the sheet away.)
        let deadline = Date().addingTimeInterval(3)
        while !element.isHittable, app.frame.contains(element.frame), Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
        for _ in 0..<12 where !element.isHittable {
            if element.frame.midY < app.frame.midY { drag(from: 0.35, to: 0.75) } else { drag(from: 0.75, to: 0.35) }
        }
        guard element.isHittable else { throw NotReached(why: "\(what) is there but cannot be touched (\(element.frame), screen \(app.frame))") }
    }

    /// A slow drag that is held at its end, so the page stops where the finger does.
    private func drag(from: CGFloat, to: CGFloat) {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: from))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: to))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .default, thenHoldForDuration: 0.1)
    }

    // MARK: Pictures

    private func picture(_ screen: GalleryScreen) throws {
        let order = GalleryScreens.all.firstIndex { $0.name == screen.name } ?? 0
        var layout = settledLayout()
        for page in 1...(screen.pages ? maxPages : 1) {
            let title = String(format: "%03d.%02d--", order, page) + screen.name + "--" + look.name
            keep(title)
            let findings = ScreenChecks.run(on: app, screen: screen.name)
            guard screen.pages else {
                note(findings, "checks--" + title)
                return
            }
            // A little less than a page, so nothing falls between two pictures.
            drag(from: 0.80, to: 0.25)
            let next = settledLayout()
            let atEnd = next == layout
            note(findings + (atEnd ? ScreenChecks.behindTabBar(on: app) : []), "checks--" + title)
            if atEnd { return }
            layout = next
        }
        XCTFail("\(screen.name) (\(look.name)) has more than \(maxPages) pages, or never comes to rest")
    }

    /// The picture, and what VoiceOver reads on it.
    private func keep(_ title: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot(), quality: .original)
        shot.name = "gallery--" + title
        shot.lifetime = .keepAlways
        test.add(shot)
        note(ScreenChecks.reading(of: app), "reading--" + title)
    }

    private func note(_ lines: [String], _ name: String) {
        let report = XCTAttachment(string: (lines.isEmpty ? ["nothing found"] : lines).joined(separator: "\n") + "\n")
        report.name = name
        report.lifetime = .keepAlways
        test.add(report)
    }

    /// What is where, once it has stopped moving (two readings alike), or after 5 readings.
    private func settledLayout() -> [String] {
        var last = ScreenChecks.layout(of: app)
        for _ in 0..<4 {
            let now = ScreenChecks.layout(of: app)
            if now == last { return now }
            last = now
        }
        return last
    }

    private func fail(_ screen: GalleryScreen, _ why: String) {
        let hierarchy = XCTAttachment(string: "\(screen.name) (\(look.name)): \(why)\n\n" + app.debugDescription)
        hierarchy.name = "not-reached--\(screen.name)--\(look.name)"
        hierarchy.lifetime = .keepAlways
        test.add(hierarchy)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "not-reached-screen--\(screen.name)--\(look.name)"
        shot.lifetime = .keepAlways
        test.add(shot)
        XCTFail("\(screen.name) (\(look.name)) was not reached: \(why)")
    }
}
