import Foundation
import JarvisCore
import JarvisKit
import SwiftUI
import UIKit

/// Starts the app model over a heavy user's files, lets it run a task in front and one in the
/// background, and counts the drawings (README.md).
@main
@MainActor
struct Main {
    /// Most drawings of all screens together. What was counted when this was written stands
    /// beside each; a task has room for a few more events, waiting has none.
    enum Limit {
        static let launch = 20 // 9 to 11: the lists once, the setup as its checks answer
        static let nothingNew = 0 // 0
        static let taskInFront = 80 // 56, of which 27 are the run view
        static let waiting = 0 // 0
        static let taskInBackground = 12 // 9: it was asked for, it began and it ended
        static let comingBack = 8 // 4
    }

    static func main() async throws {
        let history = CommandLine.arguments.dropFirst().first.flatMap(Int.init) ?? 200
        let base = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        try HeavyUse.write(to: JarvisPaths(directory: base.appendingPathComponent("Jarvis-playground", isDirectory: true)),
                           size: HeavyUse.Size(history: history))
        print("\(history) past tasks, 200 skills, 100 workflows, 200 learned routines")

        let began = ContinuousClock.now
        let model = AppModel(launch: LaunchOptions(arguments: ["-jarvis-playground", "-jarvis-regular-tabs"]))
        print("AppModel.init: \(milliseconds(ContinuousClock.now - began)) ms on the main thread, of which most makes the playground's model files")
        let redraws = Redraws(mainScreens(model))
        let main = MainThreadWatch()
        var isFine = true

        /// Does `work`, waits until the model has come to rest, reports and compares.
        func count(_ what: String, atMost limit: Int, _ work: () async throws -> Void) async throws {
            redraws.reset()
            main.start()
            try await work()
            try await Task.sleep(for: .milliseconds(400))
            let held = main.stop()
            let each = redraws.counts.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", ")
            let all = ObservableObjectPublisher.sends
            let fine = redraws.total <= limit && all == 0
            isFine = isFine && fine
            print("\(fine ? "ok    " : "FAILED")  \(what): \(redraws.total) drawings, at most \(limit)\(each.isEmpty ? "" : " (\(each))")"
                + (all == 0 ? "" : "; \(all) times every view was told") + "; main thread held \(milliseconds(held)) ms at the longest")
        }
        func runTask() async throws {
            model.ask("Turn off Wi-Fi")
            // Jarvis still looks whether everything is there: Ask says that the touch was taken.
            guard model.isStarting else {
                print("FAILED  nothing shows that the task was taken")
                exit(1)
            }
            repeat { try await Task.sleep(for: .milliseconds(20)) } while model.isRunning
        }

        try await count("start and first refresh", atMost: Limit.launch) {
            model.sceneIsVisible(true)
            model.sceneBecameActive(true)
            await model.refresh()
        }
        guard model.history.count == history, model.skillList.count == 200, model.workflowList.count == 100, model.memory.flows.count == 200 else {
            print("FAILED  the files are not on the screens: \(model.history.count) tasks, \(model.skillList.count) skills, "
                + "\(model.workflowList.count) workflows, \(model.memory.flows.count) routines")
            exit(1)
        }
        try await count("refresh with nothing new", atMost: Limit.nothingNew) { await model.refresh() }
        model.settings.firstUseApproval = false
        try await Task.sleep(for: .milliseconds(200))
        try await count("a task of 2 steps in front", atMost: Limit.taskInFront, runTask)
        guard model.live.status == .done, model.viewerTimeline.steps.count == 2, model.history.first?.task == "Turn off Wi-Fi" else {
            print("FAILED  the task did not end on the run view: \(model.live.status)")
            exit(1)
        }
        model.dismissRun()
        model.setRemoteEnabled(true)
        try await Task.sleep(for: .seconds(1))
        try await count("3 s with remote control on and nothing happening", atMost: Limit.waiting) { try await Task.sleep(for: .seconds(3)) }

        UIApplication.shared.applicationState = .background
        model.sceneBecameActive(false)
        model.voiceSceneChanged(.background)
        model.sceneIsVisible(false)
        try await count("the same task in the background", atMost: Limit.taskInBackground, runTask)
        UIApplication.shared.applicationState = .active
        try await count("coming back", atMost: Limit.comingBack) {
            model.voiceSceneChanged(.active)
            model.sceneIsVisible(true)
            model.sceneBecameActive(true)
        }
        guard model.live.status == .done, model.viewerTimeline.steps.count == 2 else {
            print("FAILED  the task of the background is not on the run view: \(model.live.status)")
            exit(1)
        }
        exit(isFine ? 0 : 1)
    }
}

func milliseconds(_ d: Duration) -> String {
    String(format: "%.1f", Double(d.components.seconds) * 1_000 + Double(d.components.attoseconds) / 1e15)
}

/// How long the main actor does not get a turn: asks for one again and again from another thread.
final class MainThreadWatch: @unchecked Sendable {
    private let lock = NSLock()
    private var longest = Duration.zero
    private var isOn = false

    func start() {
        lock.withLock { (longest, isOn) = (.zero, true) }
        Thread.detachNewThread { [self] in
            while lock.withLock({ isOn }) {
                let asked = ContinuousClock.now
                let turn = DispatchSemaphore(value: 0)
                DispatchQueue.main.async { turn.signal() }
                turn.wait()
                let took = ContinuousClock.now - asked
                lock.withLock { longest = max(longest, took) }
                usleep(500)
            }
        }
    }

    func stop() -> Duration {
        lock.withLock {
            isOn = false
            return longest
        }
    }
}
