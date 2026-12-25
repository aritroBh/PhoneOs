import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// `SessionDriver` against the real core: each IO failure maps to the right event.
@Suite("SessionDriver failure mapping", .timeLimit(.minutes(1)))
struct DriverFailureTests {
    /// Before: a failed `ActResult` with the error's text. The runner may have done it and only
    /// the answer is missing, so it is unknown now, and the model is told that.
    @Test("a runner command error becomes an unknown ActResult and the run recovers")
    func runnerCommandError() async throws {
        let h = Harness()
        h.phone.state.withLock { $0.failingCommands = 1 }
        let (result, updates) = try await h.run()

        #expect(result.outcome.status == .success)
        #expect(updates.contains(.ioFailed(.act, message: "runner connection reset", willRetry: false)))
        let failedAct = updates.contains { update in
            if case .effectCompleted(.act, .actResult(let r)) = update {
                // It had no typed reason: the model read "failed: runner connection reset" and
                // took it for "it did not happen", while the command may well have reached the
                // phone before the connection went.
                return !r.ok && r.error == "runner connection reset" && r.failure == .unanswered
            }
            return false
        }
        #expect(failedAct)
        // Before: "failed: runner connection reset".
        #expect(h.model.requests.contains { $0.user.contains("it may or may not have happened, check the screen") }, "the model is told")
        #expect(!h.model.requests.contains { $0.user.contains("failed") })
        #expect(h.memory.saves.count == 1)
    }

    @Test("a transient snapshot error is retried")
    func transientSnapshotError() async throws {
        let h = Harness()
        h.phone.state.withLock { $0.failingSnapshots = 1 }
        let (result, updates) = try await h.run()
        #expect(result.outcome.status == .success)
        #expect(updates.contains(.ioFailed(.observe, message: "runner snapshot failed", willRetry: true)))
        #expect(h.memory.saves.count == 1)
    }

    @Test("a runner that cannot be read: observeFailed until the core's budget, then Failed (not cancelled)")
    func unreadableScreen() async throws {
        let h = Harness()
        h.phone.state.withLock { $0.failingSnapshots = 1_000 }
        let (result, updates) = try await h.run()
        let budget = Int(try defaultPolicy().maxConsecutiveFailures)
        #expect(result.endReason == .sessionFinished)
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("Could not read the screen"), "\(result.outcome.summary)")
        #expect(h.phone.snapshots == 3 * budget, "3 attempts per observe, \(budget) observes")
        #expect(updates.filter(\.isIOFailure).count == 3 * budget)
        let failedEvents = updates.filter {
            if case .effectCompleted(_, .observeFailed(let reason)) = $0 { return reason == "runner snapshot failed" }
            return false
        }
        #expect(failedEvents.count == budget)
        #expect(h.model.callCount == 0)
        #expect(h.memory.saves.count == 1)
    }

    @Test("a model error becomes ModelFailed and the core finishes failed")
    func modelError() async throws {
        var h = Harness()
        h.model = FakeModel { _, _ in throw InjectedError(message: "out of memory") }
        let (result, _) = try await h.run()
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("out of memory"))
        #expect(result.endReason == .sessionFinished)
        #expect(h.memory.saves.count == 1)
    }

    @Test("a model that does not answer in time times out")
    func modelTimeout() async throws {
        var h = Harness()
        let latch = Latch()
        h.model = FakeModel { _, _ in
            await latch.hang()
            return doneJSON
        }
        h.configuration.inferTimeout = .milliseconds(150)
        // The model never answers while the run lasts: only the limit can end it.
        let (result, _) = try await h.run()
        latch.release()
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("timed out"))
        #expect(h.memory.saves.count == 1)
    }

    @Test("a hung runner command times out as an unknown ActResult")
    func actTimeout() async throws {
        var h = Harness()
        let latch = Latch()
        h.phone = FakePhone(commandHang: latch)
        h.configuration.actTimeout = .milliseconds(100)
        h.model = FakeModel { request, call in
            if call == 1 { return try await wifiOffScript(request, call) }
            // Before: "failed: act timed out after ...".
            #expect(request.user.contains("it may or may not have happened, check the screen"))
            return #"{"thought":"stop","action":"fail","reason":"runner stuck"}"#
        }
        let (result, _) = try await h.run()
        latch.release()
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary == "runner stuck")
        #expect(h.memory.saves.count == 1)
    }

    @Test("a failing confirmation UI counts as a decline")
    func confirmationFailure() async throws {
        var h = Harness()
        h.gate = FakeGate(confirmReply: .fail)
        h.model = FakeModel { request, call in
            if request.user.contains("the owner declined") {
                return #"{"thought":"stop","action":"fail","reason":"not confirmed"}"#
            }
            return try await wifiOffScript(request, call)
        }
        let (result, updates) = try await h.run()
        #expect(result.outcome.status == .failed)
        // On runner text the first question is already the row tap: nothing ran.
        #expect(h.phone.page == .settings)
        #expect(updates.contains(.ioFailed(.confirm, message: "no confirmation UI", willRetry: false)))
        #expect(h.memory.saves.count == 1)
    }

    @Test("a confirmation nobody answers ends the run: nothing is done, nothing more is asked, and the owner did not decline (APP-14)")
    func confirmationTimesOut() async throws {
        var h = Harness()
        let latch = Latch()
        defer { latch.release() }
        h.gate = FakeGate(confirmReply: .hang(latch))
        h.configuration.humanTimeout = .milliseconds(80)
        // (This model would go on to ask for the same again.)
        let (result, updates) = try await h.run()
        guard case .noAnswer = result.endReason else { Issue.record("\(result.endReason)"); return }
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary == "Jarvis asked you something and got no answer, so it stopped.")
        #expect(updates.filter { if case .confirmationPending = $0 { true } else { false } }.count == 1)
        #expect(h.phone.commands.isEmpty, "\(h.phone.commands)")
        #expect(h.model.callCount == 1)
    }

    @Test("an unanswered question stops the run as noAnswer")
    func questionFailure() async throws {
        var h = Harness()
        h.gate = FakeGate(answerReply: .fail)
        h.model = FakeModel { _, _ in #"{"thought":"?","action":"ask_user","question":"Which one?"}"# }
        let (result, _) = try await h.run()
        #expect(result.endReason == .noAnswer("notification dismissed"))
        // It was .cancelled, "Cancelled by the owner.": nobody cancelled anything, and a workflow
        // that goes on after a failed step ended there.
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary == "Jarvis asked you something and got no answer, so it stopped.")
        #expect(h.model.callCount == 1)
        #expect(h.memory.saves.count == 1)
    }

    @Test("an unknown tool is a failed ToolResult, never a throw")
    func unknownTool() async throws {
        var h = Harness()
        // Registered for the config, then removed, so the core accepts the call but the
        // host no longer knows it.
        SampleTools.registerEcho(in: h.tools)
        let tools = h.tools
        h.model = FakeModel { request, call in
            if call == 1 {
                tools.unregister("echo")
                return #"{"thought":"tool","action":"call_tool","name":"echo","args":{"text":"x"}}"#
            }
            #expect(request.user.contains("unknown tool"))
            return doneJSON
        }
        let (result, updates) = try await h.run()
        // The model says `done` straight after the failed step: the core finishes it
        // `Failed` ("Not confirmed: the last step failed …"), not a success.
        #expect(result.outcome.status == .failed)
        #expect(result.outcome.summary.contains("Not confirmed"))
        #expect(result.outcome.summary.contains("unknown tool"))
        #expect(updates.contains { update in
            if case .effectCompleted(.callTool, .toolResult(let r)) = update { return !r.ok }
            return false
        })
    }
}
