import Foundation
import Testing
@testable import JarvisKit

// What the runner does when the app in front gives no tree (`HungApp`).

@Suite("An app that gives no tree")
struct HungAppTests {
    private let app = "com.example.feed"
    private let springBoard = TopLayer.springBoard

    /// Looks at `app` from `at` on, one after the other, each ending after 5 s without an
    /// answer, until a step is something else than a report. When that was, and the step.
    private func looks(_ hung: inout HungApp, _ app: String, from at: UInt64) -> (at: UInt64, step: HungApp.Step) {
        var now = at
        while true {
            let step = hung.gaveNoTree(app, .noAnswer, lookBeganMs: now, nowMs: now + 5_000)
            now += 5_000
            if step != .report || now > at + 120_000 { return (now, step) }
        }
    }

    @Test("one that hangs gets 20 s from the first look on; then the Home Screen, then Settings, then the owner")
    func hangs() {
        var hung = HungApp()
        let first = looks(&hung, app, from: 1_000)
        #expect(first.at == 21_000)
        #expect(first.step == .goHome)
        #expect(hung.gaveNoTree(app, .noAnswer, lookBeganMs: 16_000, nowMs: 27_000) == .openSettings)
        #expect(hung.gaveNoTree(app, .noAnswer, lookBeganMs: 16_000, nowMs: 33_000) == .report)
        #expect(looks(&hung, app, from: 33_000).step == .report)
    }

    @Test("it has to happen before Jarvis gives up: the core allows four looks in a row to fail")
    func inTime() {
        var hung = HungApp()
        let steps = (0..<4).map { hung.gaveNoTree(app, .noAnswer, lookBeganMs: $0 * 5_010, nowMs: ($0 + 1) * 5_010) }
        #expect(steps == [.report, .report, .report, .goHome])
    }

    @Test("a tree in between, and it starts anew", arguments: ["com.example.feed", "com.apple.springboard"])
    func comesBack(_ readable: String) {
        var hung = HungApp()
        #expect(looks(&hung, app, from: 0).step == .goHome)
        hung.gaveTree()
        #expect(looks(&hung, app, from: 100_000).at == 120_000)
    }

    @Test("another app has its own time")
    func another() {
        var hung = HungApp()
        #expect(hung.gaveNoTree(app, .noAnswer, lookBeganMs: 0, nowMs: 15_000) == .report)
        #expect(hung.gaveNoTree("com.example.other", .noAnswer, lookBeganMs: 15_000, nowMs: 21_000) == .report)
        #expect(hung.gaveNoTree(app, .noAnswer, lookBeganMs: 21_000, nowMs: 26_000) == .report)
    }

    @Test("the Home Screen itself hangs: going there does not help")
    func homeScreen() {
        var hung = HungApp()
        #expect(looks(&hung, springBoard, from: 0).step == .openSettings)
        #expect(looks(&hung, springBoard, from: 20_000).step == .report)
    }

    @Test("one that is just starting is looked at again for 5 s, then reported")
    func starting() {
        var hung = HungApp()
        for now in stride(from: UInt64(0), to: 5_000, by: 250) {
            #expect(hung.gaveNoTree(app, .notThere, lookBeganMs: 0, nowMs: now) == .lookAgain)
        }
        #expect(hung.gaveNoTree(app, .notThere, lookBeganMs: 0, nowMs: 5_000) == .report)
        // The next look has its own 5 s.
        #expect(hung.gaveNoTree(app, .notThere, lookBeganMs: 5_100, nowMs: 5_200) == .lookAgain)
        // Never the Home Screen: an app that has gone is no app that hangs.
        #expect(hung.gaveNoTree(app, .notThere, lookBeganMs: 60_000, nowMs: 66_000) == .report)
    }

    @Test("a page that cannot be read is reported at once and left alone", arguments: [
        TreeRequestFailure.tooDeep, .empty, .other("XCTDaemonErrorDomain 41"),
    ])
    func unreadable(_ failure: TreeRequestFailure) {
        var hung = HungApp()
        #expect(hung.gaveNoTree(app, failure, lookBeganMs: 0, nowMs: 100) == .report)
        #expect(hung.gaveNoTree(app, failure, lookBeganMs: 60_000, nowMs: 90_000) == .report)
    }

    @Test("what Jarvis hears names the app and for how long, and nothing of its screen")
    func report() {
        var hung = HungApp()
        _ = hung.gaveNoTree(app, .noAnswer, lookBeganMs: 1_000, nowMs: 6_000)
        _ = hung.gaveNoTree(app, .noAnswer, lookBeganMs: 8_000, nowMs: 13_400)
        #expect(String(describing: hung.report(.noAnswer, nowMs: 13_400)) == "com.example.feed: the app did not answer in time (12 s now)")
        #expect(String(describing: hung.report(.tooDeep, nowMs: 13_400)) == "com.example.feed: the page is nested too deep to be read")
    }
}
