import JarvisCore
import Testing
@testable import JarvisKit

/// The approval sheet comes up complete, at its final height.
@Suite("When a question comes up")
struct QuestionArrivalTests {
    private func request(_ summary: String) -> ConfirmRequest {
        ConfirmRequest(category: .delete, summary: summary, app: "dev.jarvis.demo.settings", phoneOnly: false, rows: [],
                       stage: .whole, verb: .tap, target: nil)
    }

    private func pending(_ request: ConfirmRequest) -> RunEvent { .update(.confirmationPending(request)) }

    @Test("a question waits for the event that says what is asked, and for no other")
    func waitsForItsEvent() {
        var arrival = QuestionArrival()
        let asked = request("Delete the account?")
        let prompt = HumanPrompt.confirm(id: 1, request: asked)
        #expect(!arrival.isComplete(prompt), "its picture is not known yet")
        let reply = arrival.take(.reply("{}"))
        #expect(!reply, "a reply says nothing about a question")
        let other = arrival.take(pending(request("Send the message?")))
        #expect(other)
        #expect(!arrival.isComplete(prompt), "that was about another question")
        let own = arrival.take(pending(asked))
        #expect(own)
        #expect(arrival.isComplete(prompt))
    }

    /// The same question asked twice: the first one's picture is not the second one's.
    @Test("after an answer the next question waits again, also when it asks the same")
    func forgets() {
        var arrival = QuestionArrival()
        let asked = request("Delete the account?")
        _ = arrival.take(pending(asked))
        #expect(arrival.isComplete(.confirm(id: 1, request: asked)))
        arrival.forget()
        #expect(!arrival.isComplete(.confirm(id: 2, request: asked)))
    }

    @Test("what has no picture never waits: a question in words, a workflow's yes or no, and the end of a question")
    func withoutPicture() {
        let arrival = QuestionArrival()
        #expect(arrival.isComplete(nil))
        #expect(arrival.isComplete(.question(id: 1, text: "Which network?")))
        #expect(arrival.isComplete(.yesNo(id: 2, text: "Go on?")))
    }

    @Test("no question stays away longer than a moment")
    func patience() {
        #expect(QuestionArrival.patience > .zero && QuestionArrival.patience <= .milliseconds(300))
    }
}
