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

    @Test("a pulled page is let go where the finger stopped: it slows down to a standstill and stays there", arguments: [
        (Point(x: 200, y: 740), Point(x: 200, y: 440)), (Point(x: 220, y: 233), Point(x: 240, y: 703)),
        (Point(x: 200, y: 400), Point(x: 200, y: 370)), (Point(x: 200, y: 400), Point(x: 200, y: 401)),
    ])
    func pull(_ from: Point, _ to: Point) throws {
        let way = try #require(Touching.pull(from: from, to: to))
        #expect(way.first == Touching.Position(x: from.x, y: from.y, at: 0))
        #expect(way.dropFirst().first?.at == Touching.grip, "the finger is down before it moves")
        let steps = zip(way, way.dropFirst()).map { a, b in (time: b.at - a.at, points: abs(b.y - a.y)) }
        #expect(steps.allSatisfy { $0.time > 0 }, "two positions at one time")
        let forwards = zip(way, way.dropFirst()).allSatisfy { a, b in (b.y - a.y) * (to.y - from.y) >= 0 }
        #expect(forwards, "the finger went back")
        // What a list hears of last: six positions at the end, all the same.
        let last = way.suffix(7)
        #expect(last.allSatisfy { $0.x == to.x && $0.y == to.y })
        #expect(last.last!.at - last.first!.at >= 0.09)
        // Before that never faster than the step before, once it slows down.
        let speeds = steps.dropFirst().map { $0.points / $0.time }
        #expect(speeds.allSatisfy { $0 <= Touching.speed * 1.01 })
        let slowing = speeds.suffix(12)
        #expect(zip(slowing, slowing.dropFirst()).allSatisfy { $1 <= $0 * 1.01 }, "\(speeds)")
        #expect(way.last!.at < 1.2, "Jarvis waits for it")
    }

    @Test("sideways a page is thrown, and no way is no drag")
    func noPull() {
        #expect(Touching.pull(from: Point(x: 350, y: 400), to: Point(x: 50, y: 400)) == nil)
        #expect(Touching.pull(from: Point(x: 50, y: 400), to: Point(x: 50, y: 400)) == nil)
        #expect(Touching.pull(from: Point(x: .nan, y: 400), to: Point(x: 50, y: 100)) == nil)
        #expect(Touching.pull(from: Point(x: 50, y: 400), to: Point(x: 50, y: .infinity)) == nil)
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
