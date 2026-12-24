import XCTest

/// Opens every screen in `GalleryScreens` and keeps a picture of it, here at the normal text
/// size; the two classes below do the same at the largest accessibility text size, and with
/// Bold Text and Increase Contrast. The contact sheet (`contact-sheet.html` in the run's
/// artifact, made by `scripts/contact-sheet.py`) shows them side by side.
///
/// Every picture is also checked: Xcode's own accessibility audit, and `ScreenChecks` (every
/// control has a name and is large enough to touch, nothing sticks out of the screen).
class ScreenGalleryUITests: XCTestCase {
    var look: GalleryLook { .normal }

    override func setUpWithError() throws {
        try super.setUpWithError()
        // One screen that cannot be reached must not cost the pictures of the others.
        continueAfterFailure = true
        // The most the command line allows a test (`sim-qa.sh`): a list with long screens takes
        // several minutes at the largest text size.
        executionTimeAllowance = 480
    }

    @MainActor func testFirstRun() { walk(GalleryScreens.firstRun) }
    @MainActor func testSetupNotices() { walk(GalleryScreens.setupNotices) }
    @MainActor func testSetupPages() { walk(GalleryScreens.setupPages) }
    @MainActor func testAsk() { walk(GalleryScreens.ask) }
    // Not `testRun`: every XCTestCase already has a property of that name.
    @MainActor func testRunStates() { walk(GalleryScreens.run) }
    @MainActor func testQuestions() { walk(GalleryScreens.questions) }
    @MainActor func testSkills() { walk(GalleryScreens.skills) }
    @MainActor func testWorkflows() { walk(GalleryScreens.workflows) }
    @MainActor func testWorkflowEditor() { walk(GalleryScreens.workflowEditor) }
    @MainActor func testApps() { walk(GalleryScreens.apps) }
    @MainActor func testControl() { walk(GalleryScreens.control) }
    @MainActor func testPhoneTest() { walk(GalleryScreens.phoneTest) }
    @MainActor func testConnections() { walk(GalleryScreens.connections) }
    @MainActor func testModels() { walk(GalleryScreens.models) }
    @MainActor func testBackup() { walk(GalleryScreens.backup) }
    @MainActor func testRemoteControl() { walk(GalleryScreens.remote) }
    @MainActor func testControlAnotherPhone() { walk(GalleryScreens.controller) }
    @MainActor func testActivityAndAway() { walk(GalleryScreens.activityAndAway) }

    /// The approval sheet, heard instead of seen: what will happen, where, the warning, then the
    /// buttons, and Approve last. The picture stands above the question, so the order on the
    /// screen is not the order it is read in.
    @MainActor
    func testApprovalSheetIsReadInOrder() throws {
        let app = try GalleryWalk(test: self, look: look).open("approval-delete")
        let order = ScreenChecks.order(of: app, identifiersStartingWith: "confirm.")
        let wanted = ["confirm.title", "confirm.summary", "confirm.app", "confirm.category", "confirm.decline", "confirm.approve"]
        XCTAssertEqual(order.filter(wanted.contains), wanted, "the whole order: \(order)")
        XCTAssertEqual(order.first, "confirm.title", "VoiceOver would not start at the question")
    }

    /// A name used twice would show one picture in the other's place.
    func testEveryScreenHasItsOwnName() {
        let names = GalleryScreens.all.map(\.name)
        XCTAssertEqual(Set(names).count, names.count, "a name is used twice: \(names.sorted())")
    }

    @MainActor
    private func walk(_ screens: [GalleryScreen]) {
        GalleryWalk(test: self, look: look).visit(screens)
    }
}

/// The largest text size there is (Settings, Accessibility, Larger Text, the slider at its end).
final class ScreenGalleryLargestTextUITests: ScreenGalleryUITests {
    override var look: GalleryLook { .largestText }
}

final class ScreenGalleryBoldContrastUITests: ScreenGalleryUITests {
    override var look: GalleryLook { .boldContrast }
}
