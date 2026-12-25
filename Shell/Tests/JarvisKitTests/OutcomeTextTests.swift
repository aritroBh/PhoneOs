import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// How a run ended, in words for the person holding the phone.
@Suite("Outcomes for the owner", .timeLimit(.minutes(1)))
struct OutcomeTextTests {
    @Test("the core's closing sentences are said to the owner", arguments: [
        ("Cancelled by the owner.", "You stopped it."),
        ("Step budget used up (40 steps).", "Jarvis took 40 steps, the most for one task, and was not finished."),
        ("Gave up after 5 failed actions in a row.", "Jarvis gave up: 5 steps in a row did not work."),
        ("Stopped: com.apple.Passbook is on the deny list, so Jarvis will not operate it.", "Stopped: Jarvis never works in Wallet."),
        ("Blocked: the owner already declined a send-message action.",
         "Stopped: Jarvis was about to ask again for something you had declined (send message)."),
        ("Blocked: the owner did not let Jarvis act in Notes.", "Stopped: you did not let Jarvis act in Notes."),
        ("Not done: the owner declined Tap 'Pay', and nothing was done after that. (The agent said: Paid)",
         "Not done: you declined Tap 'Pay', and nothing was done after that. (Jarvis said: Paid)"),
        ("Not confirmed: the last step failed (tap [3]), and nothing worked after it. (The agent said: Sent)",
         "Not confirmed: the last step failed (tap [3]), and nothing worked after it. (Jarvis said: Sent)"),
        ("Model error: no route to host", "The language model did not answer: no route to host"),
        ("Stuck: tap 'Next' was chosen again after 3 repetitions and two warnings.",
         "Jarvis got stuck: it kept choosing the same step (tap 'Next')."),
        ("Stuck: the same 2 steps were chosen again after 5 rounds and two warnings: tap 'Add to Cart', tap 'Back'.",
         "Jarvis got stuck: it went round in circles (tap 'Add to Cart', tap 'Back')."),
        ("Stuck: the same steps kept leading back to the same screen.", "Jarvis got stuck: it went round in circles."),
        ("Stuck: the same action kept being chosen on an unchanged screen.",
         "Jarvis got stuck: it kept choosing the same step, and nothing changed."),
        ("Step 2 was cancelled: Cancelled by the owner.", "Step 2 was stopped: You stopped it."),
        ("Step 1 failed: Time budget used up..", "Step 1 did not work: Jarvis ran out of time for this task."),
        ("Step 1 failed: the skill \"x\" does not exist.", "Step 1 did not work: the skill \"x\" does not exist."),
        ("Stopped at step 2: \"the owner said yes\" did not hold.", "Stopped at step 2: you did not say yes."),
        ("Stopped at step 1: the question was not answered.", "Stopped at step 1: nobody answered the question."),
        ("Stopped at step 2: \"the last step succeeded\" did not hold.", "Stopped at step 2: the step before it did not work."),
        ("Stopped at step 3: \"the last result mentions sunny\" did not hold.", "Stopped at step 3: the result did not mention “sunny”."),
    ])
    func reworded(core: String, owner: String) {
        #expect(OwnerText.outcome(core) { $0 == "com.apple.Passbook" ? "Wallet" : $0 } == owner)
    }

    @Test("what the model wrote stays as it is", arguments: [
        "Wi-Fi is off", "", "The owner declined the invitation, so I told Sam.", "Step by step guide opened", "Step 2 of the recipe is on screen",
        "Cancelled by the owner of the shop.", "Done.", "Done with the list.",
    ])
    func untouched(summary: String) {
        #expect(OwnerText.outcome(summary) == summary)
    }

    /// A workflow's result begins with "Done. ", and stood under the title "Done". What follows
    /// is the last step's own answer: it stays as it is, even when it reads like the core.
    /// (Was: the whole text stays.)
    @Test("a workflow's result does not repeat its title", arguments: [
        ("Done. The list is on its way.", "The list is on its way."),
        ("Done. Cancelled by the owner.", "Cancelled by the owner."),
        ("Done. Done. Twice.", "Done. Twice."),
    ])
    func titleOnce(summary: String, shown: String) {
        #expect(OwnerText.outcome(summary) == shown)
    }

    /// The sentences are recognised by their beginnings. If the core words one differently the
    /// owner would see the core's text again, so its source is read here.
    @Test("the core still writes the sentences that are recognised")
    func coreStillWritesThem() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent()
        let sources = try ["core/jarvis-agent/src/session.rs", "core/jarvis-agent/src/session/routine.rs",
                           "core/jarvis-skills/src/run.rs", "Shell/Sources/JarvisKit/Driver/SessionDriver.swift"]
            .map { try String(contentsOf: root.appendingPathComponent($0), encoding: .utf8) }.joined()
        for sentence in OwnerText.cores + OwnerText.whole.keys {
            #expect(sources.contains(sentence), "the core no longer writes: \(sentence)")
        }
    }

    @Test("a run the owner stops says so, through the real core")
    func stopped() async throws {
        let dir = scratchDirectory("outcome")
        defer { try? FileManager.default.removeItem(at: dir) }
        let coordinator = JarvisCoordinator(paths: JarvisPaths(directory: dir), selection: .demo, demoDelay: .zero)
        // Nobody answers: the run waits for the approval until it is stopped.
        let broker = HumanPromptBroker()
        let run = Task { await coordinator.run(task: "Turn off Wi-Fi", settings: JarvisSettings(), human: broker) { _ in } }
        try await eventually("the first question") { broker.pending != nil }
        run.cancel()
        guard case .finished(_, let result) = try await value(of: run, "the stopped run to end") else {
            Issue.record("not started")
            return
        }
        #expect(OwnerText.outcome(result.outcome.summary) == "You stopped it.", "the core said: \(result.outcome.summary)")
    }
}
