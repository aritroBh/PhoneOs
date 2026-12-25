import JarvisKit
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
    /// Swipes the sheet that this is on down, until it has gone.
    case pullDown(String)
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

    /// What it is about, when it is still there afterwards.
    var subject: String? {
        switch self {
        case .tap(let id), .turnOn(let id), .turnOff(let id), .tapSwitch(let id), .wait(let id), .ready(let id), .show(let id): id
        case .type(_, let id), .waitText(let id, _): id
        case .tab, .tapFirst, .pullDown, .back, .bar, .waitName, .gone: nil
        }
    }
}

/// A way the phone is set up. The app changes from one to the other while it runs (`GallerySignal`).
struct GalleryLook: Equatable {
    var name: String
    var signal: GallerySignal

    static let normal = GalleryLook(name: "normal", signal: .normal)
    /// The largest accessibility text size there is (Settings, Accessibility, Larger Text, the
    /// slider at its end).
    static let largestText = GalleryLook(name: "largest-text", signal: .largestText)
    /// Bold Text and Increase Contrast.
    static let boldContrast = GalleryLook(name: "bold-contrast", signal: .boldContrast)

    static let all = [normal, largestText, boldContrast]
}

/// Walks through a list of screens, taking and checking a picture of each in every look.
@MainActor
final class GalleryWalk {
    /// A step that did not work, in words.
    private struct NotReached: Error { var why: String }

    private let test: XCTestCase
    /// The first one is the one the screens are walked to in.
    let looks: [GalleryLook]
    private var look: GalleryLook
    private let app = XCUIApplication()
    /// How long an element may take to appear: a demo run with 1.5 s a call needs about 15 s to
    /// its end, a pairing over the in-memory transport a few; a slow simulator doubles that.
    private let patience: TimeInterval = 45
    /// Pages of one long screen. Control has about 6 at the largest text size; a screen that never
    /// ends stops here.
    private let maxPages = 24
    /// What the checks found on all screens of this walk, for the one failure at its end.
    private var findings: [String] = []

    /// When `sim-qa.sh --stop-after` wants the last picture taken, so that there is time left to
    /// export them: a run that is cut off exports nothing.
    private static let stopAt = ProcessInfo.processInfo.environment["JARVIS_STOP_AT"].flatMap(TimeInterval.init).map(Date.init(timeIntervalSince1970:))

    init(test: XCTestCase, looks: [GalleryLook] = GalleryLook.all) {
        self.test = test
        self.looks = looks
        look = looks[0]
    }

    /// Pictures `screens`, or only those of them whose name is in `wanted`; the way to these goes
    /// through the others.
    func visit(_ screens: [GalleryScreen], only wanted: Set<String>? = nil) {
        var lost: String?
        for (index, screen) in screens.enumerated() {
            let isWanted = wanted?.contains(screen.name) ?? true
            // Nothing of what goes on from here is wanted.
            guard isWanted || screens[index...].dropFirst().prefix(while: { $0.arguments == nil }).contains(where: { wanted?.contains($0.name) ?? true })
            else { continue }
            if let stopAt = Self.stopAt, Date() > stopAt {
                XCTFail("no time left for \(screens[index...].map(\.name).joined(separator: ", "))")
                break
            }
            if screen.arguments != nil {
                launch(screen)
                lost = nil
            } else if let lost {
                XCTFail("\(screen.name) was not pictured: it goes on from \(lost), which was not reached")
                continue
            }
            do {
                for step in screen.steps { try perform(step) }
                if isWanted { try picture(screen) }
            } catch {
                lost = screen.name
                fail(screen, (error as? NotReached)?.why ?? String(describing: error))
            }
        }
        if !findings.isEmpty {
            XCTFail("\(findings.count) findings on these screens (ScreenChecks.accepted lists what is right as it is):\n" + findings.joined(separator: "\n"))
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
        _ = settledPicture()
        return app
    }

    /// Has the app show itself in another look.
    func show(_ wanted: GalleryLook) throws {
        guard wanted != look else { return }
        _ = try ask(wanted.signal)
        look = wanted
        _ = settledPicture()
    }

    private func launch(_ screen: GalleryScreen) {
        app.launchArguments = ["-jarvis-playground", "-jarvis-reset", "-jarvis-regular-tabs", "-jarvis-gallery"] + (screen.arguments ?? [])
        app.launch()
        look = looks[0]
    }

    // MARK: Signals

    /// The app's last answer.
    private static var answer: GallerySignal?

    private func ask(_ request: GallerySignal) throws -> GallerySignal {
        GallerySignal.listen(for: GallerySignal.answers) { Self.answer = $0 }
        Self.answer = nil
        request.post()
        let deadline = Date().addingTimeInterval(10)
        while Self.answer == nil, Date() < deadline { RunLoop.current.run(until: Date().addingTimeInterval(0.02)) }
        guard let answer = Self.answer else { throw NotReached(why: "the app did not answer \(request.rawValue)") }
        return answer
    }

    // MARK: Steps

    private func element(_ identifier: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    /// `waitForExistence` looks for the first time after a second. Most are there at once.
    private func appears(_ element: XCUIElement, within seconds: TimeInterval) -> Bool {
        element.exists || element.waitForExistence(timeout: seconds)
    }

    private func perform(_ step: GalleryStep) throws {
        switch step {
        case .tab(let title):
            let inBar = app.tabBars.buttons[title]
            let tab = appears(inBar, within: 10) ? inBar : app.buttons[title].firstMatch
            guard appears(tab, within: 5) else { throw NotReached(why: "there is no tab \(title)") }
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
            guard appears(toggle, within: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            try bringIntoReach(toggle, identifier)
            // At the row's trailing edge, where the switch itself stands.
            toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        case .type(let text, let identifier):
            let field = element(identifier)
            try tap(field, identifier)
            field.typeText(text)
        case .pullDown(let identifier):
            guard appears(element(identifier), within: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            guard app.pullSheetDown(by: element(identifier)) else { throw NotReached(why: "the sheet with \(identifier) stayed") }
        case .back:
            let button = app.navigationBars.buttons.element(boundBy: 0)
            guard appears(button, within: 10) else { throw NotReached(why: "there is no back button") }
            button.tap()
        case .bar(let title):
            let button = app.navigationBars.buttons[title].firstMatch
            guard appears(button, within: 10) else { throw NotReached(why: "the bar has no button \(title)") }
            button.tap()
        case .waitName(let name):
            let named = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", name)).firstMatch
            guard appears(named, within: patience) else { throw NotReached(why: "\"\(name)\" did not appear") }
        case .show(let identifier):
            guard appears(element(identifier), within: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            try bringIntoReach(element(identifier), identifier)
        case .wait(let identifier):
            guard appears(element(identifier), within: patience) else { throw NotReached(why: "\(identifier) did not appear") }
        case .ready(let identifier):
            guard appears(element(identifier), within: patience) else { throw NotReached(why: "\(identifier) did not appear") }
            try waitUntilUsable(element(identifier), identifier)
        case .waitText(let identifier, let text):
            let wanted = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", identifier, text)).firstMatch
            guard appears(wanted, within: patience) else { throw NotReached(why: "\(identifier) never said \"\(text)\"") }
        case .gone(let identifier):
            guard element(identifier).waitForNonExistence(timeout: patience) else { throw NotReached(why: "\(identifier) stayed") }
        }
    }

    private func tap(_ element: XCUIElement, _ what: String) throws {
        guard appears(element, within: patience) else { throw NotReached(why: "\(what) did not appear") }
        try bringIntoReach(element, what)
        try waitUntilUsable(element, what)
        element.tap()
    }

    /// Some controls can be used only a moment after they appeared (`strayTapGuard`).
    private func waitUntilUsable(_ element: XCUIElement, _ what: String) throws {
        let deadline = Date().addingTimeInterval(5)
        while !element.isEnabled {
            guard Date() < deadline else { throw NotReached(why: "\(what) cannot be used") }
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
    }

    /// Sets a switch (`"1"` is on).
    private func turn(_ identifier: String, to value: String) throws {
        let toggle = app.switches[identifier].firstMatch
        guard appears(toggle, within: patience) else { throw NotReached(why: "\(identifier) did not appear") }
        try bringIntoReach(toggle, identifier)
        if (toggle.value as? String) != value { toggle.tap() }
        // Some rows only toggle when the switch at their trailing edge is hit.
        if (toggle.value as? String) != value { toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap() }
        guard (toggle.value as? String) == value else { throw NotReached(why: "\(identifier) did not turn \(value == "1" ? "on" : "off")") }
    }

    /// Scrolls until an element that is off the screen or under a bar can be touched: from the
    /// page's top, page by page.
    private func bringIntoReach(_ element: XCUIElement, _ what: String) throws {
        if element.isHittable { return }
        // On the screen but not to be touched yet: a sheet is still coming up.
        let deadline = Date().addingTimeInterval(3)
        while app.frame.contains(element.frame), Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
            if element.isHittable { return }
        }
        _ = try ask(.top)
        for _ in 0..<maxPages {
            if element.isHittable { return }
            guard try ask(.next) == .done else { break }
        }
        guard element.isHittable else { throw NotReached(why: "\(what) is there but cannot be touched (\(element.frame), screen \(app.frame))") }
    }

    // MARK: Pictures

    /// A screen in every look, page by page when it is a long one; then it is as it was before.
    private func picture(_ screen: GalleryScreen) throws {
        let order = GalleryScreens.all.firstIndex { $0.name == screen.name } ?? 0
        for look in looks {
            try show(look)
            if screen.pages { _ = try ask(.top) } else if look != looks[0] { try keepInPicture(screen.steps.compactMap(\.subject).last) }
            for page in 1...maxPages {
                let title = String(format: "%03d.%02d--", order, page) + screen.name + "--" + look.name
                let shot = settledPicture()
                keep(XCTAttachment(data: shot, uniformTypeIdentifier: "public.png"), "gallery--" + title)
                let snapshot = try app.snapshot()
                var found = ScreenChecks.run(on: snapshot)
                // Once is enough: what it looks at is the same in every look, or tested on the
                // colours themselves (PaletteTests).
                if look == looks[0] { found += ScreenChecks.audit(app, seen: snapshot, in: shot) }
                note(ScreenChecks.reading(of: snapshot), "reading--" + title)
                let atEnd = !screen.pages ? false : try ask(.next) == .end
                if atEnd { found += ScreenChecks.behindTabBar(in: snapshot) }
                report(found, on: screen, title)
                if !screen.pages || atEnd { break }
                if page == maxPages { XCTFail("\(screen.name) (\(look.name)) has more than \(maxPages) pages") }
            }
        }
        try show(looks[0])
        if screen.pages { _ = try ask(.top) }
    }

    /// After the text has grown: scrolls down until what the last step was about can be seen again.
    private func keepInPicture(_ identifier: String?) throws {
        guard let identifier, !ScreenChecks.canBeSeen(identifier, in: try app.snapshot()) else { return }
        _ = try ask(.top)
        while !ScreenChecks.canBeSeen(identifier, in: try app.snapshot()) {
            guard try ask(.next) == .done else { return }
        }
    }

    /// The screen, once two pictures in a row are the same. A spinner or a cursor in a field never
    /// comes to rest: then as it is after two seconds.
    private func settledPicture() -> Data {
        let deadline = Date().addingTimeInterval(2)
        var last = XCUIScreen.main.screenshot().pngRepresentation
        while Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.1))
            let now = XCUIScreen.main.screenshot().pngRepresentation
            if now == last { return now }
            last = now
        }
        return last
    }

    /// The accepted findings are left out of the failure, not out of the report.
    private func report(_ found: [ScreenChecks.Finding], on screen: GalleryScreen, _ title: String) {
        let lines = found.map { finding in
            guard let accepted = ScreenChecks.accepted.first(where: { screen.name.hasPrefix($0.screen) && finding.text.contains($0.text) }) else {
                if finding.counts { findings.append("\(screen.name) (\(look.name)): \(finding.text)") }
                return finding.text
            }
            return "\(finding.text) (accepted: \(accepted.reason))"
        }
        note(lines, "checks--" + title)
    }

    private func note(_ lines: [String], _ name: String) {
        keep(XCTAttachment(string: (lines.isEmpty ? ["nothing found"] : lines).joined(separator: "\n") + "\n"), name)
    }

    private func keep(_ attachment: XCTAttachment, _ name: String) {
        attachment.name = name
        attachment.lifetime = .keepAlways
        test.add(attachment)
    }

    private func fail(_ screen: GalleryScreen, _ why: String) {
        keep(XCTAttachment(string: "\(screen.name) (\(look.name)): \(why)\n\n" + app.debugDescription), "not-reached--\(screen.name)--\(look.name)")
        keep(XCTAttachment(screenshot: XCUIScreen.main.screenshot()), "not-reached-screen--\(screen.name)--\(look.name)")
        XCTFail("\(screen.name) (\(look.name)) was not reached: \(why)")
    }
}
