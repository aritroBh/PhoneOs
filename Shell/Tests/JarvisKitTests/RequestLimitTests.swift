import Foundation
import Testing
@testable import JarvisKit

@Suite("The time limit of a request for a tree")
struct RequestLimitTests {
    @Test("a limit both sides took holds, and there is nothing to say")
    func holds() {
        let limit = RequestLimit(wanted: 5, refusal: nil, own: 5)
        #expect(limit.holds)
        #expect(limit.note == nil)
    }

    /// iOS 27.2 (run 51694700935): every look said only "no time limit", and nobody knew which side
    /// had said no.
    @Test("one that does not hold says which side has another, with both numbers")
    func says() {
        let other = RequestLimit(wanted: 5, refusal: nil, own: 60)
        #expect(!other.holds)
        #expect(other.note == "the time limit for a tree may not hold: 5 s were asked for, XCTest has 60 s")

        let refused = RequestLimit(wanted: 20, refusal: "com.apple.dt.xctest.automation-support.error 5", own: 20)
        #expect(!refused.holds)
        #expect(refused.note == "the time limit for a tree may not hold: 20 s were asked for, "
            + "iOS did not take it (com.apple.dt.xctest.automation-support.error 5)")

        let neither = RequestLimit(wanted: 5, refusal: "XCTest has no call for it", own: 0.25)
        #expect(neither.note == "the time limit for a tree may not hold: 5 s were asked for, "
            + "iOS did not take it (XCTest has no call for it), XCTest has 0.25 s")

        #expect(RequestLimit(wanted: 5, refusal: nil, own: nil).note
            == "the time limit for a tree may not hold: 5 s were asked for, XCTest does not say which it has")
        #expect(RequestLimit(wanted: 5, refusal: nil, own: .infinity).note?.contains("XCTest has inf s") == true)
    }

    @Test("an error is told by its numbers: its words can quote the screen")
    func numbers() {
        let error = NSError(domain: "com.apple.dt.xctest.automation-support.error", code: 5, userInfo: [
            NSLocalizedDescriptionKey: "Error getting snapshot for element \"Balance 1,204.55\"", "accessibility-error": -25_201,
        ])
        #expect(RequestLimit.words(error) == "com.apple.dt.xctest.automation-support.error 5, accessibility -25201")
        #expect(RequestLimit.words(NSError(domain: "a", code: -1)) == "a -1")
    }
}
