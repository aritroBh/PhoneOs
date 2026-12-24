import Foundation
import Testing
@testable import JarvisKit

/// How long the runner goes on looking while an app is opening (`OpeningWatch`): the pure part of
/// `XCUITestPhoneRunner.snapshot` (the first UI test run on iOS 27, 51668506539).
@Suite("An app that is opening is not an app Jarvis cannot identify (OpeningWatch)")
struct OpeningWatchTests {
    @Test("SpringBoard alone: watched for long; no clear reading: shorter; a system surface: one more look")
    func patience() {
        let watch = OpeningWatch()
        #expect(watch.patience(surface: nil, reading: .springBoardAlone) == OpeningWatch.limit)
        #expect(watch.patience(surface: nil, reading: .unclear) == OpeningWatch.unclearLimit)
        for surface in SystemSurface.allCases {
            #expect(watch.patience(surface: surface, reading: .springBoardAlone) == OpeningWatch.secondLook, "\(surface)")
        }
        #expect(OpeningWatch.secondLook < OpeningWatch.unclearLimit)
        #expect(OpeningWatch.unclearLimit < OpeningWatch.limit)
    }

    @Test("a watch that ended in vain is not repeated before the next command")
    func oncePerCommand() {
        var watch = OpeningWatch()
        watch.ended(named: false)
        #expect(watch.patience(surface: nil, reading: .springBoardAlone) == OpeningWatch.secondLook)
        watch.ended(named: false)
        #expect(watch.patience(surface: nil, reading: .springBoardAlone) == OpeningWatch.secondLook)
        watch.commandSent()
        #expect(watch.patience(surface: nil, reading: .springBoardAlone) == OpeningWatch.limit)
        watch.ended(named: false)
        watch.ended(named: true)
        #expect(watch.patience(surface: nil, reading: .springBoardAlone) == OpeningWatch.limit, "an app had a name in between")
    }

    @Test("the longest look fits into the runner's own deadline for a read")
    func fitsTheDeadline() {
        // Two settling pauses of 700 ms (after the command, after the app has a name), and at
        // least 3 s for the two looks themselves (the slowest look of that run took 1 s).
        let pauses = Duration.milliseconds(1_400)
        #expect(OpeningWatch.limit + pauses + .seconds(3) <= JarvisRunnerTiming.serverRead)
    }

    @Test("the watch ends as soon as the app has a name")
    func endsWithTheName() async throws {
        var readings = 0
        let named = try await OpeningWatch.watch(for: .seconds(30), every: .milliseconds(2)) {
            readings += 1
            return readings == 3
        }
        #expect(named)
        #expect(readings == 3)
    }

    @Test("the watch gives up when its time is over, and always reads at least once")
    func givesUp() async throws {
        var readings = 0
        let named = try await OpeningWatch.watch(for: .milliseconds(40), every: .milliseconds(10)) {
            readings += 1
            return false
        }
        #expect(!named)
        #expect(readings >= 1)
        readings = 0
        #expect(try await OpeningWatch.watch(for: .milliseconds(5), every: .seconds(60)) {
            readings += 1
            return true
        })
        #expect(readings == 1, "a pause longer than the patience is cut to it")
    }

    @Test("a cancelled look stops watching")
    func cancelled() async {
        let task = Task {
            try await OpeningWatch.watch(for: .seconds(60), every: .milliseconds(5)) { false }
        }
        try? await Task.sleep(for: .milliseconds(20))
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
    }
}
