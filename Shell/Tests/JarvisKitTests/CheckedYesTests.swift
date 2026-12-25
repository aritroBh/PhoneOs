import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A shop at its checkout: one button pays. What was tapped is counted.
private final class Checkout: PhoneRunner {
    static let bundleId = "com.example.shop"
    private let taps = Mutex(0)
    var paid: Int { taps.withLock { $0 } }

    func frontBundleId() async throws -> String? { Self.bundleId }
    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        let size = DemoPhone.screenSize
        let line = { (role: Role, words: String, y: Double) in DemoPhone.node(role, words, Rect(x: 16, y: y, width: 361, height: 44)) }
        let rows = paid == 0 ? [line(.staticText, "Total $20.00", 120), line(.button, "Pay $20.00", 200)] : [line(.staticText, "Thank you", 120)]
        let page = DemoPhone.node(.application, "Shop", Rect(x: 0, y: 0, width: size.width, height: size.height), rows)
        return RunnerObservation(root: page, appBundleId: Self.bundleId, appName: "Shop", screenSize: size, lockState: .unlocked)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        if case .tap = command { taps.withLock { $0 += 1 } }
        return RunnerResult(ok: true, error: nil)
    }
}

/// "Face ID before payments, purchases and account changes": the yes on Jarvis's own sheet.
@Suite("The owner's yes, with iOS's check where they want it", .timeLimit(.minutes(1)))
@MainActor
struct CheckedYesTests {
    /// The button of the sheet with everything behind it.
    @MainActor
    private final class Sheet {
        let broker: HumanPromptBroker
        let owner = FakeOwner()
        var settings = JarvisSettings(ownerCheckBeforePaying: true)
        private(set) var refused: HumanPrompt.ID?
        private(set) lazy var yes = CheckedYes(broker: broker, owner: OwnerCheck(port: owner), settings: { [unowned self] in settings },
                                              refused: { [unowned self] in refused = $0 })

        init(_ broker: HumanPromptBroker = HumanPromptBroker()) {
            self.broker = broker
            owner.locks(isThere: true)
        }

        /// A question of this kind, and the task that waits for its answer.
        func ask(_ category: RiskCategory, phoneOnly: Bool = false) async throws -> (HumanPrompt, Task<OwnerDecision, any Error>) {
            let last = broker.latestPromptId
            let request = ConfirmRequest(category: category, summary: "Go on", app: "com.example.shop", phoneOnly: phoneOnly, stage: .whole, verb: .tap)
            let answer = Task { [broker] in try await broker.decide(request) }
            try await eventually("the question") { broker.pending.map { $0.id > last } ?? false }
            return (try #require(broker.pending), answer)
        }
    }

    private nonisolated static let checked: Set<RiskCategory> = [.payment, .purchase, .accountChange]
    private nonisolated static let all = RiskCategoryOption.allCases.map(\.core) + [.none, .firstUse]

    @Test("a payment, a purchase and an account change wait for iOS's yes; every other yes counts at once", arguments: all)
    func whichQuestions(category: RiskCategory) async throws {
        let sheet = Sheet()
        let (prompt, answer) = try await sheet.ask(category)
        if Self.checked.contains(category) {
            sheet.owner.whileAsked = { #expect(sheet.broker.pending == prompt, "the yes counted before iOS had answered") }
        }
        sheet.yes.approve(prompt)
        #expect((sheet.broker.pending == nil) == !Self.checked.contains(category))
        #expect(try await answer.value == OwnerDecision(approved: true, byPhone: true))
        #expect(sheet.owner.asked == (Self.checked.contains(category) ? [OwnerCheck.Reason.approval.text] : []))
        #expect(sheet.refused == nil)
    }

    /// "Delete account" is asked as a deletion.
    @Test("a deletion or a password that may be an account change as well needs the check, too; no other question does", arguments: all)
    func mayBeMore(category: RiskCategory) async throws {
        let sheet = Sheet()
        let (prompt, answer) = try await sheet.ask(category, phoneOnly: true)
        sheet.yes.approve(prompt)
        #expect(try await answer.value.approved)
        #expect(sheet.owner.asked.isEmpty != Self.checked.union([.delete, .credential]).contains(category))
    }

    @Test("switched off, or on a phone without a passcode, every yes counts at once", arguments: [true, false])
    func notAsked(isOff: Bool) async throws {
        let sheet = Sheet()
        if isOff { sheet.settings = JarvisSettings() } else { sheet.owner.hasPasscode = false }
        let (prompt, answer) = try await sheet.ask(.payment)
        sheet.yes.approve(prompt)
        #expect(sheet.broker.pending == nil && sheet.owner.asked.isEmpty)
        #expect(try await answer.value.approved)
    }

    @Test("iOS did not confirm the owner, or they cancelled: the question stays open and can be answered either way")
    func notTheOwner() async throws {
        for approves in [true, false] {
            let sheet = Sheet()
            sheet.owner.isThere = false
            let (prompt, answer) = try await sheet.ask(.purchase)
            sheet.yes.approve(prompt)
            try await eventually("the no from iOS") { sheet.refused == prompt.id }
            #expect(sheet.broker.pending == prompt)
            if approves {
                sheet.owner.isThere = true
                sheet.owner.whileAsked = { #expect(sheet.refused == nil, "what was said about the last try still stands there") }
                sheet.yes.approve(prompt)
            } else {
                // A no needs nobody's face.
                #expect(sheet.broker.decline(prompt.id))
            }
            #expect(try await answer.value.approved == approves)
            #expect(sheet.owner.asked.count == (approves ? 2 : 1))
        }
    }

    @Test("a second touch while iOS's page comes up is no second question, and no no")
    func twoTouches() async throws {
        let sheet = Sheet()
        let (prompt, answer) = try await sheet.ask(.payment)
        sheet.owner.whileAsked = {
            sheet.yes.approve(prompt)
            for _ in 0..<20 { await Task.yield() }
            #expect(sheet.refused == nil && sheet.broker.pending == prompt)
        }
        sheet.yes.approve(prompt)
        #expect(try await answer.value.approved)
        #expect(sheet.owner.asked.count == 1)
    }

    /// The phone locked, the time was up, Stop: the question that comes next may ask for more.
    @Test("the question goes while iOS's page is up: the late yes answers nothing, and the next question has a check of its own")
    func goneMeanwhile() async throws {
        let sheet = Sheet()
        let (first, answer) = try await sheet.ask(.payment)
        var second: (HumanPrompt, Task<OwnerDecision, any Error>)?
        sheet.owner.whileAsked = {
            sheet.owner.whileAsked = nil
            sheet.broker.withdraw(first.id)
            second = try? await sheet.ask(.payment)
        }
        sheet.yes.approve(first)
        await #expect(throws: HumanPromptError.withdrawn) { try await answer.value }
        try await eventually("the next question") { second != nil }
        let next = try #require(second)
        for _ in 0..<50 { await Task.yield() }
        #expect(sheet.broker.pending == next.0, "a yes to the question before answered this one")
        // Within the minute in which iOS's yes holds for the same thing: this is another one.
        sheet.yes.approve(next.0)
        #expect(try await next.1.value.approved)
        #expect(sheet.owner.asked.count == 2)
    }

    @Test("only the button of an approval says yes: a question in words and a workflow's question are no approvals")
    func otherQuestions() async throws {
        let sheet = Sheet()
        let words = Task { try await sheet.broker.answer("Which card?") }
        try await eventually("the question") { sheet.broker.pending != nil }
        let prompt = try #require(sheet.broker.pending)
        sheet.yes.approve(prompt)
        #expect(sheet.broker.pending == prompt && sheet.owner.asked.isEmpty)
        #expect(sheet.broker.reply(prompt.id, "The blue one"))
        #expect(try await words.value == "The blue one")
    }

    /// With "Paying or buying" switched off there would be no question, and so no check.
    @Test("such a question is asked whatever the owner switched off before; the others stay off")
    func alwaysAsked() throws {
        var settings = JarvisSettings(relaxedCategories: RiskCategoryOption.allCases)
        func asked() throws -> Set<RiskCategory> {
            var policy = try defaultPolicy()
            settings.apply(to: &policy)
            return Set(policy.confirm).subtracting([.firstUse])
        }
        #expect(try asked().isEmpty)
        settings.ownerCheckBeforePaying = true
        #expect(try asked() == Self.checked)
        #expect(RiskCategoryOption.allCases.filter(settings.isAlwaysAsked).map(\.core) == [.payment, .purchase, .accountChange])
        // What the owner had said comes back with the switch.
        #expect(!settings.asksBefore(.payment))
        settings.ownerCheckBeforePaying = false
        #expect(try asked().isEmpty)
    }

    @Test("the demo phone's account is deleted after iOS's yes only; its Wi-Fi goes off without one")
    func deletedAccount() async throws {
        for (task, asks) in [("Delete my account", true), ("Turn off Wi-Fi", false)] {
            let h = AppHarness("checked-yes-demo", rules: ScriptedOwner.Rules(approve: [.firstUse]))
            defer { h.cleanUp() }
            let sheet = Sheet(h.owner.broker)
            let run = try h.center.start(task).get()
            while h.center.isBusy {
                try await eventually("the next question or the end") { !h.center.isBusy || h.owner.broker.pending != nil }
                guard let prompt = h.owner.broker.pending else { break }
                sheet.yes.approve(prompt)
                try await eventually("the answer") { h.owner.broker.pending?.id != prompt.id }
            }
            #expect(try await value(of: run, "the task").outcome.status == .success)
            #expect(sheet.owner.asked == (asks ? [OwnerCheck.Reason.approval.text] : []), "\(task)")
        }
    }

    /// Through the real core and driver.
    @Test("a task that pays: nothing is paid before iOS has confirmed the owner, and then once", arguments: [true, false])
    func throughTheCore(isOwner: Bool) async throws {
        let phone = Checkout()
        let model = ScriptedModel(steps: [.tap("Pay $20.00", role: "Button"), .done("Paid")])
        let settings = JarvisSettings(relaxedCategories: [.payment, .purchase], ownerCheckBeforePaying: true)
        let h = AppHarness("checked-yes", rules: ScriptedOwner.Rules(approve: [.firstUse]), settings: settings,
                           demoRunner: { _, _ in phone }, demoModel: { _ in model })
        defer { h.cleanUp() }
        let sheet = Sheet(h.owner.broker)
        sheet.settings = settings
        sheet.owner.isThere = isOwner
        let run = try h.center.start("Pay for my order").get()
        func question() -> RiskCategory? {
            if case .confirm(_, let request)? = h.owner.broker.pending { request.category } else { nil }
        }
        try await eventually("the question about paying") { question() == .payment || question() == .purchase }
        let prompt = try #require(h.owner.broker.pending)
        sheet.owner.whileAsked = { #expect(phone.paid == 0) }
        sheet.yes.approve(prompt)
        if !isOwner {
            try await eventually("the no from iOS") { sheet.refused == prompt.id }
            #expect(h.owner.broker.pending == prompt && phone.paid == 0 && h.center.isBusy)
            h.owner.broker.decline(prompt.id)
        }
        let status = try await value(of: run, "the task").outcome.status
        #expect(status == (isOwner ? .success : .failed) && phone.paid == (isOwner ? 1 : 0), "\(status)")
        #expect(sheet.owner.asked.count == 1)
    }
}
