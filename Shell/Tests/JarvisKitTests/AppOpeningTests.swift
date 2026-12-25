import Foundation
import Testing
@testable import JarvisKit

// What the runner does while an app that it opened is not in front yet (`AppOpening`).

@Suite("Opening an app")
struct AppOpeningTests {
    /// The steps at every half second, until one ends the wait.
    private func steps(limit: Double = 13, inFrontAt: Double = .infinity, front: String? = nil, alertAt: Double = .infinity) -> [AppOpening.Step] {
        var opening = AppOpening(limit: .seconds(limit))
        var steps: [AppOpening.Step] = []
        for half in 0..<100 {
            let at = Double(half) / 2
            let step = opening.next(isInFront: at >= inFrontAt, front: front, alert: at >= alertAt, waited: .milliseconds(half * 500))
            steps.append(step)
            if step == .isThere || step == .giveUp { break }
        }
        return steps
    }

    @Test("an app that opens in its time is opened once")
    func opens() {
        #expect(steps(inFrontAt: 0) == [.isThere])
        #expect(!steps(inFrontAt: 4).contains(.otherWay))
        #expect(steps(inFrontAt: 4).last == .isThere)
    }

    @Test("one that does not come is opened the other way, once, after 5 s")
    func otherWay() {
        let slow = steps(inFrontAt: 9)
        #expect(slow.filter { $0 == .otherWay }.count == 1)
        #expect(slow.firstIndex(of: .otherWay) == 10)
        #expect(slow.last == .isThere)
    }

    @Test("one that never comes ends in time for an answer")
    func never() {
        let steps = steps(front: "com.example.other")
        #expect(steps.last == .giveUp)
        #expect(steps.count == 27)
    }

    @Test("Apple's page about privacy, or a question of iOS, is ready for a look at once")
    func inBetween() {
        #expect(steps(front: AppOpening.privacyPage) == [.isThere])
        #expect(steps(alertAt: 2).last == .isThere)
        #expect(steps(alertAt: 2).count == 5)
    }
}
