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

    /// Two taps stood under "3 steps": the core counts the model's last word as well.
    @Test("a task has as many steps as its list shows", arguments: [
        (3, true, 3, 2), // two taps, and the word that it is done
        (2, true, 0, 2), // from memory: no model, no last word
        (3, false, 3, 3), // stopped or failed: that word never came
        (0, true, 1, 0), // answered from its instructions
    ])
    func stepsTaken(counted: Int, succeeded: Bool, modelCalls: Int, shown: Int) {
        #expect(OwnerText.stepsTaken(counted, succeeded: succeeded, modelCalls: modelCalls) == shown)
    }

    @Test("a line of parts can break after a dot, never before it")
    func line() {
        #expect(OwnerText.line(["Done", "Settings", "2 steps"]) == "Done\u{00A0}· Settings\u{00A0}· 2 steps")
        #expect(OwnerText.line(["Done"]) == "Done")
        #expect(OwnerText.line([]) == "")
    }

    @Test("a control is called what the owner would call it; an unknown kind keeps its name", arguments: [
        ("Cell", "Row"), ("StaticText", "Text"), ("SecureTextField", "Password field"), ("Image", "Picture"),
        ("Button", "Button"), ("Switch", "Switch"), ("Slider", "Slider"), ("", ""),
    ])
    func control(role: String, name: String) {
        #expect(OwnerText.control(role) == name)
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
        live.result = RunResult(
            outcome: Outcome(status: .success, summary: "Done.", steps: 2, durationMs: 4_000),
            endReason: .sessionFinished, memory: .saved, effectCount: 3, modelCalls: 3
        )
        #expect(live.caption == "SETTINGS", "a run that is over is at no step")
    }

    /// A learned task reads no list of the screen, and the list has the app's name.
    @Test("a learned task's caption has the app's name, not its id")
    func captionOfALearnedTask() {
        var live = LiveRun()
        live.app = "com.apple.Preferences"
        live.stepNumber = 1
        let name: (String) -> String = { $0 == "com.apple.Preferences" ? "Settings" : $0 }
        #expect(live.caption(appName: name) == "SETTINGS · STEP 1")
        live.sightApp = "Notes (com.apple.mobilenotes)"
        #expect(live.caption(appName: name) == "NOTES · STEP 1", "what the screen itself says comes first")
        #expect(live.sightAppName == "Notes")
    }

    @Test("a learned step is shown with what the Live view found there; the others keep their words")
    func shownSteps() {
        var live = LiveRun()
        live.steps = [
            LiveRun.Step(id: 0, label: "Open Settings", source: .model, state: .done),
            LiveRun.Step(id: 1, label: "Tap the learned control", source: .replay, state: .done),
            LiveRun.Step(id: 2, label: "Tap the learned control", source: .replay, state: .running),
        ]
        let captions = ["Opening Settings", "Tap \u{201C}Wi-Fi\u{201D}", ""]
        #expect(live.shownSteps(captions: captions).map(\.label) == ["Open Settings", "Tap \u{201C}Wi-Fi\u{201D}", "Tap the learned control"])
        #expect(live.shownSteps(captions: ["one"]) == live.steps, "a list that is not of these steps names none of them")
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
