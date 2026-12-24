import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

/// The small texts the screens share, and the ones of a running task.
@Suite("Texts for the owner")
struct OwnerTextTests {
    @Test("steps are counted in words", arguments: [(0, "0 steps"), (1, "1 step"), (2, "2 steps"), (24, "24 steps")])
    func steps(count: Int, text: String) {
        #expect(OwnerText.steps(count) == text)
    }

    @Test("a duration is seconds, then minutes; never zero, never negative", arguments: [
        (-5, "1 second"), (0, "1 second"), (499, "1 second"), (1_499, "1 second"), (1_500, "2 seconds"), (59_400, "59 seconds"),
        (59_600, "1 minute"), (60_000, "1 minute"), (120_000, "2 minutes"), (143_000, "2 min 23 s"), (Int.max, "153722867280912 min 56 s"),
    ])
    func duration(ms: Int, text: String) {
        #expect(OwnerText.duration(ms: ms) == text)
    }

    @Test("steps and time on one line")
    func stepsAndTime() {
        #expect(OwnerText.stepsAndTime(steps: 1, ms: 4_000) == "1 step · 4 seconds")
    }

    @Test("a run at work has one name, whether it finds its way or repeats a learned one")
    func working() {
        #expect(LiveRun.Status.driving.title == "Working")
        #expect(LiveRun.Status.replaying.title == "Working")
        #expect(LiveRun.Source.model.title == nil, "the ordinary case needs no word")
        #expect(LiveRun.Source.replay.title == "learned")
        #expect(LiveRun.Source.tool.title == "app action")
    }

    @Test("the caption names the app and the step, never the step limit")
    func caption() {
        var live = LiveRun(maxSteps: 40)
        #expect(live.caption == "JARVIS")
        live.app = "Settings"
        #expect(live.caption == "SETTINGS")
        live.stepNumber = 2
        #expect(live.caption == "SETTINGS · STEP 2")
    }

    @Test("steps read as what Jarvis does, without a number or a name from the code")
    func stepLabels() {
        let live = LiveRun()
        #expect(live.describe(.longPress(element: 3, durationMs: 800), source: .replay) == "Press and hold the learned control")
        #expect(live.describe(.wait(ms: 800), source: .model) == "Wait a moment")
        #expect(live.describe(.callTool(name: "clock_now", argsJson: "{}"), source: .tool) == "Clock now")
        #expect(live.describe(.callTool(name: "_", argsJson: "{}"), source: .tool) == "App action")
        #expect(live.describe(.tapPoint(x: 1, y: 2), source: .model) == "Tap a spot on the screen")
    }
}
