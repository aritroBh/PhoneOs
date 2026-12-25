import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// How long the finger stays, and when an app that was just opened takes a touch.

@Suite("How the runner touches")
struct TouchingTests {
    @Test("a tap is longer than a switch misses and far shorter than a long press")
    func tap() {
        #expect(Touching.tap >= 0.15 && Touching.tap <= 0.3)
    }

    @Test("a drag up or down ends with a rest; sideways it throws the page", arguments: [
        (Point(x: 200, y: 700), Point(x: 200, y: 200), true),
        (Point(x: 200, y: 200), Point(x: 220, y: 700), true),
        (Point(x: 350, y: 400), Point(x: 50, y: 400), false),
        (Point(x: 50, y: 400), Point(x: 350, y: 440), false),
    ])
    func drags(_ from: Point, _ to: Point, _ rests: Bool) {
        #expect((Touching.rest(from: from, to: to) > 0) == rests)
    }

    private let app = "com.example.mail"

    @Test("the first touch in an app that was closed comes 2.8 s after it opened, not before")
    func fresh() {
        var fresh = FreshApp()
        let tap = RunnerCommand.tap(x: 1, y: 1)
        #expect(fresh.wait(before: tap, in: app, nowMs: 5_000) == .zero)
        fresh.opened(app, nowMs: 10_000)
        #expect(fresh.wait(before: tap, in: app, nowMs: 10_000) == .milliseconds(2_800))
        #expect(fresh.wait(before: tap, in: app, nowMs: 11_500) == .milliseconds(1_300))
        #expect(fresh.wait(before: tap, in: app, nowMs: 12_800) == .zero)
        #expect(fresh.wait(before: tap, in: app, nowMs: 60_000) == .zero)
    }

    @Test("only a touch or a key for that app waits")
    func others() {
        var fresh = FreshApp()
        fresh.opened(app, nowMs: 0)
        for command in [RunnerCommand.typeText(text: "a"), .longPress(x: 1, y: 1, durationMs: 800), .pressKey(key: .return)] {
            #expect(fresh.wait(before: command, in: app, nowMs: 0) > .zero)
        }
        for command in [RunnerCommand.pressKey(key: .home), .launchApp(bundleId: app), .wait(ms: 100)] {
            #expect(fresh.wait(before: command, in: app, nowMs: 0) == .zero)
        }
        #expect(fresh.wait(before: .tap(x: 1, y: 1), in: TopLayer.springBoard, nowMs: 0) == .zero)
    }
}
