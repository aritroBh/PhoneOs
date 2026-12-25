import XCTest
import JarvisKit

/// Making a backup, and restoring one that another app hands over at launch (`ExampleBackup`,
/// through a folder like iOS's inbox). In playground mode, so on the demo phone's own stores.
final class BackupUITests: QATestCase {
    @MainActor
    private func launch(_ arguments: [String]) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-jarvis-playground", "-jarvis-reset"] + arguments
        app.launch()
        return app
    }

    @MainActor
    private func openTab(_ title: String, in app: XCUIApplication) {
        let inBar = app.tabBars.buttons[title]
        (inBar.waitForExistence(timeout: 5) ? inBar : app.buttons[title].firstMatch).tap()
    }

    @MainActor
    private func element(_ identifier: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    /// Scrolls until the element can be touched.
    @MainActor
    private func reach(_ element: XCUIElement, _ what: String, in app: XCUIApplication, line: UInt = #line) {
        require(element, what, in: app, line: line)
        for _ in 0..<8 where !element.isHittable {
            if element.frame.midY < app.frame.midY { app.swipeDown(velocity: .slow) } else { app.swipeUp(velocity: .slow) }
        }
    }

    @MainActor
    private func tap(_ identifier: String, in app: XCUIApplication, line: UInt = #line) {
        let button = app.buttons[identifier].firstMatch
        reach(button, identifier, in: app, line: line)
        button.tap()
    }

    @MainActor
    private func type(_ text: String, into identifier: String, in app: XCUIApplication, line: UInt = #line) {
        let field = app.secureTextFields[identifier].firstMatch
        reach(field, identifier, in: app, line: line)
        field.tap()
        // What an earlier try left (a secure field shows how much, not what).
        let left = (field.value as? String)?.count ?? 0
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: left) + text)
    }

    @MainActor
    private func assertSwitch(_ identifier: String, is value: String, in app: XCUIApplication, line: UInt = #line) {
        let toggle = app.switches[identifier].firstMatch
        reach(toggle, identifier, in: app, line: line)
        XCTAssertEqual(toggle.value as? String, value, identifier, line: line)
    }

    /// Touches the switch itself, at the row's trailing edge.
    @MainActor
    private func flip(_ identifier: String, in app: XCUIApplication, line: UInt = #line) {
        let toggle = app.switches[identifier].firstMatch
        reach(toggle, identifier, in: app, line: line)
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
    }

    @MainActor
    private func openBackups(in app: XCUIApplication) {
        openTab("Control", in: app)
        tap("control.backup", in: app)
        require(element("backup.contents", in: app), "what a backup holds", in: app)
    }

    @MainActor
    func testMakeABackupWithAPassphrase() {
        let app = launch(["-jarvis-seed-examples"])
        openBackups(in: app)
        let contents = element("backup.contents", in: app).label
        XCTAssertTrue(contents.contains("4 skills, 4 workflows"), contents)

        // A passphrase that is easy to guess, or typed once, makes no file.
        let make = app.buttons["backup.make"].firstMatch
        type("1234567890", into: "backup.passphrase", in: app)
        require(element("backup.hint", in: app), "what is wrong with it", in: app)
        XCTAssertFalse(make.isEnabled)
        // Return leads to the second field, which can lie under the keyboard.
        type(ExampleBackup.passphrase + "\n", into: "backup.passphrase", in: app)
        XCTAssertFalse(make.isEnabled)
        app.secureTextFields["backup.again"].firstMatch.typeText(ExampleBackup.passphrase)
        XCTAssertTrue(make.isEnabled)
        tap("backup.make", in: app)
        let ready = element("backup.ready", in: app)
        require(ready, "the finished file", timeout: 20, in: app)
        XCTAssertTrue(ready.label.contains(".jarvisbackup") && ready.label.contains("encrypted"), ready.label)

        tap("backup.share", in: app)
        let sheet = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier IN %@", ["ActivityListView", "ShareSheet.RemoteContainerView"])).firstMatch
        require(sheet, "the share sheet", timeout: 30, in: app)
    }

    @MainActor
    func testAFileWithoutAPassphraseNeedsTheWarning() {
        let app = launch(["-jarvis-seed-examples"])
        openBackups(in: app)
        tap("backup.open", in: app)
        let warning = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Anyone who gets this file can read")).firstMatch
        require(warning, "the warning", in: app)
        app.buttons["Choose a passphrase"].firstMatch.tap()
        XCTAssertTrue(warning.waitForNonExistence(timeout: 5))
        XCTAssertFalse(app.buttons["backup.make"].firstMatch.isEnabled, "a file without a passphrase, and the owner did not agree")

        tap("backup.open", in: app)
        require(app.buttons["Without one"].firstMatch, "the warning again", in: app)
        app.buttons["Without one"].firstMatch.tap()
        require(element("backup.isOpen", in: app), "that it has no passphrase", in: app)
        tap("backup.make", in: app)
        let ready = element("backup.ready", in: app)
        require(ready, "the finished file", timeout: 20, in: app)
        XCTAssertTrue(ready.label.contains("no passphrase"), ready.label)
    }

    @MainActor
    func testRestoreAFileFromAnotherApp() {
        let app = launch(["-jarvis-open-backup"])
        type("three plain words", into: "restore.passphrase", in: app)
        tap("restore.unlock", in: app)
        require(element("restore.error", in: app), "that it is the wrong passphrase", timeout: 20, in: app)
        type(ExampleBackup.passphrase, into: "restore.passphrase", in: app)
        tap("restore.unlock", in: app)
        require(element("restore.made", in: app), "what the file holds", timeout: 20, in: app)

        // What lets Jarvis do more, and what starts by the owner's words, waits for a switch.
        assertSwitch("restore.skills", is: "1", in: app)
        assertSwitch("restore.routines", is: "0", in: app)
        assertSwitch("restore.settings", is: "1", in: app)
        assertSwitch("restore.loosen.app_trust.com.example.garden", is: "0", in: app)
        tap("restore.restore", in: app)
        let done = element("restore.done", in: app)
        require(done, "what was done", timeout: 20, in: app)
        XCTAssertTrue(done.label.contains("3 settings were changed.") && done.label.contains("4 skills were added, switched off."), done.label)
        XCTAssertFalse(done.label.contains("learned"), done.label)
        assertSwitch("restore.on.leaving-work", is: "0", in: app)

        // The first time it is switched on, its words are shown: they count as the owner's then.
        flip("restore.on.leaving-work", in: app)
        require(element("fileWords.words", in: app), "what the skill says", in: app)
        XCTAssertTrue(element("fileWords.warning", in: app).label.contains("from a file"))
        app.buttons["fileWords.cancel"].firstMatch.tap()
        XCTAssertTrue(element("fileWords.title", in: app).waitForNonExistence(timeout: 5))
        assertSwitch("restore.on.leaving-work", is: "0", in: app)
        flip("restore.on.leaving-work", in: app)
        require(element("fileWords.words", in: app), "what the skill says, again", in: app)
        app.buttons["fileWords.adopt"].firstMatch.tap()
        XCTAssertTrue(element("fileWords.title", in: app).waitForNonExistence(timeout: 5))
        assertSwitch("restore.on.leaving-work", is: "1", in: app)

        app.buttons["restore.close"].firstMatch.tap()
        openTab("Skills", in: app)
        require(app.buttons["skills.row.leaving-work"].firstMatch, "the restored skill", in: app)
    }

    @MainActor
    func testCancelChangesNothing() {
        let app = launch(["-jarvis-open-backup"])
        type(ExampleBackup.passphrase, into: "restore.passphrase", in: app)
        tap("restore.unlock", in: app)
        require(element("restore.made", in: app), "what the file holds", timeout: 20, in: app)
        tap("restore.cancel", in: app)
        XCTAssertTrue(element("restore.title", in: app).waitForNonExistence(timeout: 5))
        openTab("Skills", in: app)
        require(element("skills.empty", in: app), "no skills", in: app)
    }

    /// The first run covers the tabs: the file's sheet lies over it, and its first page has the
    /// row for a file from Files.
    @MainActor
    func testTheFirstRunTakesAFile() {
        let app = launch(["-jarvis-setup", "fresh", "-jarvis-first-run", "-jarvis-open-backup"])
        type(ExampleBackup.passphrase, into: "restore.passphrase", in: app)
        tap("restore.unlock", in: app)
        require(element("restore.made", in: app), "what the file holds", timeout: 20, in: app)
        tap("restore.cancel", in: app)
        XCTAssertTrue(element("restore.title", in: app).waitForNonExistence(timeout: 5))
        require(element("firstRun.title", in: app), "the first run", in: app)
        reach(app.buttons["backup.restore"].firstMatch, "the row on the first page", in: app)
    }

    @MainActor
    func testADamagedFileIsNotOpened() {
        let app = launch(["-jarvis-open-damaged-backup"])
        let why = element("restore.ended", in: app)
        require(why, "why it is not opened", timeout: 20, in: app)
        XCTAssertTrue(why.label.contains("damaged"), why.label)
    }
}
