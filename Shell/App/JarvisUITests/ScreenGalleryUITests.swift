import XCTest

/// Opens every screen in `GalleryScreens` and keeps a picture of it in every look: at the normal
/// text size, at the largest accessibility size, and with Bold Text and Increase Contrast. The
/// contact sheet (`contact-sheet.html` in the run's artifact, made by `scripts/contact-sheet.py`)
/// shows them side by side.
///
/// Every picture is also checked: Xcode's own accessibility audit, and `ScreenChecks` (every
/// control has a name and is large enough to touch, nothing sticks out of the screen).
final class ScreenGalleryUITests: XCTestCase {
    override func setUpWithError() throws {
        try super.setUpWithError()
        // One screen that cannot be reached must not cost the pictures of the others.
        continueAfterFailure = true
        // The most the command line allows a test (`sim-qa.sh`): a list with long screens takes
        // several minutes in all its looks.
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
    @MainActor func testPairingByCamera() { walk(GalleryScreens.pairingByCamera) }
    @MainActor func testActivityAndAway() { walk(GalleryScreens.activityAndAway) }

    /// The approval sheet, heard instead of seen: what will happen, where, the warning, then the
    /// buttons, and Approve last. The picture stands above the question, so the order on the
    /// screen is not the order it is read in.
    @MainActor
    func testApprovalSheetIsReadInOrder() throws {
        try GalleryWalk(test: self).checkApprovalOrder()
    }

    /// A name used twice would show one picture in the other's place.
    func testEveryScreenHasItsOwnName() {
        let names = GalleryScreens.all.map(\.name)
        XCTAssertEqual(Set(names).count, names.count, "a name is used twice: \(names.sorted())")
        XCTAssertEqual(GalleryScreens.onSmallPhone.filter { !names.contains($0) }, [], "the small iPhone's list names a screen that is not there")
    }

    @MainActor
    private func walk(_ screens: [GalleryScreen]) {
        GalleryWalk(test: self).visit(screens)
    }
}

/// The screens where a narrow, low display matters most (`GalleryScreens.onSmallPhone`), for the
/// smallest iPhone iOS 26 runs on. A short list: its job runs on an Intel Mac, where each step
/// takes three to five times as long.
final class ScreenGallerySmallUITests: XCTestCase {
    override func setUpWithError() throws {
        try super.setUpWithError()
        continueAfterFailure = true
        executionTimeAllowance = 480
    }

    @MainActor func testAskAndRun() { walk(GalleryScreens.ask + GalleryScreens.run) }
    @MainActor func testQuestions() { walk(GalleryScreens.questions) }
    @MainActor func testSkillsAndWorkflows() { walk(GalleryScreens.skills + GalleryScreens.workflows + GalleryScreens.workflowEditor) }
    @MainActor func testAppsAndControl() { walk(GalleryScreens.apps + GalleryScreens.control + GalleryScreens.connections) }
    @MainActor func testBackup() { walk(GalleryScreens.backup) }
    @MainActor func testRemoteAndActivity() { walk(GalleryScreens.remote + GalleryScreens.controller + GalleryScreens.activityAndAway) }

    /// Here the sheet's text scrolls, and it is iOS 26: both can read it in another order.
    @MainActor
    func testApprovalSheetIsReadInOrder() throws {
        try GalleryWalk(test: self, looks: [.normal, .largestText]).checkApprovalOrder()
    }

    @MainActor
    private func walk(_ screens: [GalleryScreen]) {
        GalleryWalk(test: self, looks: [.normal, .largestText]).visit(screens, only: GalleryScreens.onSmallPhone)
    }
}

extension GalleryWalk {
    /// The order in which VoiceOver meets the parts of the approval sheet, in every look.
    func checkApprovalOrder() throws {
        let app = try open("approval-delete")
        for look in looks {
            try show(look)
            let order = ScreenChecks.order(of: app, identifiersStartingWith: "confirm.")
            let wanted = ["confirm.title", "confirm.summary", "confirm.app", "confirm.category", "confirm.decline", "confirm.approve"]
            XCTAssertEqual(order.filter(wanted.contains), wanted, "\(look.name), the whole order: \(order)")
            XCTAssertEqual(order.first, "confirm.title", "\(look.name): VoiceOver would not start at the question")
        }
    }
}
