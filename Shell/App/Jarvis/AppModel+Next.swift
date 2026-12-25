import Foundation
import JarvisKit

/// "Do this next": what the owner types on the page of a task that runs (JarvisKit's
/// `WaitingRequests` holds the list and says when the next one may start).
extension AppModel {
    func makeWaitingRequests() -> WaitingRequests {
        let list = WaitingRequests(center: center, isInFront: { [weak self] in self?.background.keepAlive.scene != .background },
                                   ask: { [weak self] in self?.startWaiting($0, $1) ?? false })
        list.onChange = { [weak self] in
            guard let self, self.waiting != self.waitingRequests.state else { return }
            self.waiting = self.waitingRequests.state
        }
        return list
    }

    /// At launch (`init`): what an earlier launch left waits for the owner's touch.
    func startWaitingRequests() {
        let list = waitingRequests
        Task { await list.load() }
    }

    /// The one before it ended as done. Nobody is asked anything here: what cannot start without the
    /// owner stays in the list, and their touch on "Go on with the next one" says why.
    private func startWaiting(_ words: String, _ unasked: UnaskedRun?) -> Bool {
        switch askDesk.ask(words, unasked: unasked) {
        case .startedTask, .startedWorkflow:
            startedFromOutside()
            return true
        case .choose, .askArguments, .refused, .missing:
            return false
        }
    }

    /// The field "Do this next". The task may have ended while the owner typed: then it starts now,
    /// as if typed on Ask. Returns why the words are neither in the list nor running.
    func doNext(_ text: String) -> String? {
        guard center.isBusy else {
            // The reason of a refusal, and the button for it, are on Ask; so are the words.
            if askOverAResult(text, waited: false).keepsWords { unstartedText = text }
            return nil
        }
        do {
            try waitingRequests.add(text)
            return nil
        } catch {
            return error.description
        }
    }

    /// Returns why it is still there.
    func removeWaiting(_ id: WaitingRequest.ID) -> String? {
        do {
            try waitingRequests.remove(id)
            return nil
        } catch {
            return error.description
        }
    }

    /// "Go on with the next one": like a request typed on Ask, with the sheet that asks which skill
    /// or for its values.
    func goOnWithTheNext() {
        guard let words = waitingRequests.takeByTouch() else { return }
        switch askOverAResult(words, waited: true) {
        case .startedTask, .startedWorkflow: waitingRequests.hasStarted()
        // The sheet says what becomes of it (`skillSheetDismissed`).
        case .choose, .askArguments: break
        case .refused, .missing: waitingRequests.putBack()
        }
    }

    /// Asks for `words` with the result of the last task perhaps still in front. When nothing starts
    /// it goes: the sheet that asks for more, and the reason for a refusal, are on Ask under it.
    private func askOverAResult(_ words: String, waited: Bool) -> AskDesk.Answer {
        let answer = ask(words, waited: waited)
        guard showingRun, !center.isBusy else { return answer }
        let choice = skillChoice
        skillChoice = nil
        dismissRun()
        guard let choice else { return answer }
        Task {
            // iOS drops a sheet that is asked for while something is on its way out. Three seconds
            // are far more than a page takes to go.
            for _ in 0..<60 where Presented.count > 0 { try? await Task.sleep(for: .milliseconds(50)) }
            skillChoice = choice
        }
        return answer
    }
}
