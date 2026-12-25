import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

/// Launch arguments of the screen gallery (`ScreenGalleryUITests`). Each puts the playground
/// app into a state that otherwise needs a real phone behind it. Without `-jarvis-playground`
/// every one of them is off.
struct GalleryStates {
    /// `-jarvis-gallery`: the app is being pictured. Nothing moves, and it follows the test's
    /// signals (`GalleryRemote`).
    var isPictured = false
    /// `-jarvis-regular-tabs`: the tabs the owner sees (Workflows, no Playground), still on the
    /// demo phone and without network or Keychain.
    var regularTabs = false
    /// `-jarvis-seed-examples`: skills, workflows and past tasks as after a few weeks of use.
    var seedExamples = false
    /// `-jarvis-seed-long-texts`: a workflow whose texts are as long as they may be.
    var seedLongTexts = false
    /// `-jarvis-seed-heavy`: skills, workflows, past tasks and learned routines as after years of
    /// daily use (`HeavyUse`; `SpeedUITests` measures the app with them).
    var seedHeavy = false
    /// `-jarvis-seed-damaged-rules`: a rules file that cannot be used (Ask shows the warning).
    var seedDamagedRules = false
    /// `-jarvis-seed-unreadable-rules`: the rules file cannot be read, so no change is saved.
    var seedUnreadableRules = false
    /// `-jarvis-seed-unreadable-memory`: what Jarvis learned cannot be read, so a task is
    /// refused (the run view says why, and so does Ask afterwards).
    var seedUnreadableMemory = false
    /// `-jarvis-demo-slow`: every call to the demo phone takes 1.5 s, long enough to picture a
    /// run while it is going (0.35 s otherwise). A model's download takes about 30 s.
    var demoSlow = false
    /// `-jarvis-demo-stays-locked`: the demo phone never unlocks, so a run gives up waiting.
    var demoStaysLocked = false
    /// `-jarvis-demo-owner-step`: the demo phone's first tap brings up a sheet that is the
    /// owner's alone (Face ID), which goes by itself after a few seconds.
    var demoOwnerStep = false
    /// `-jarvis-demo-pictures`: the demo phone has a screen to photograph, and the Live view
    /// shows it.
    var demoPictures = false
    /// `-jarvis-remote-starts` (with `-jarvis-seed-remote-device`): every sheet has a button that
    /// lets the paired "Test Mac" start a task, as a device can at any time.
    var remoteStarts = false
    /// `-jarvis-starts-soon`: every run's page counts down as before a run that nobody touched the
    /// phone for, as long as a picture takes (5 s otherwise, `BackgroundRunning.startsAt`).
    var startsSoon = false
    /// `-jarvis-ask-long-question`: Jarvis asks a question as long as the core's questions get, with
    /// no run behind it.
    var asksLongQuestion = false
    /// `-jarvis-long-tap-guard`: `strayTapGuard` holds back for 8 s, long enough for a test on a
    /// slow simulator to tap into it.
    var longTapGuard = false
    /// `-jarvis-battery-low`: the battery is at 7 percent, without a charger.
    /// `-jarvis-low-power-mode`: iOS saves power. `nil`: neither.
    var device: DeviceState?
    /// `-jarvis-owner-refuses`: whatever takes the owner's check is refused (`PlaygroundOwnerCheck`).
    var ownerRefuses = false
    /// `-jarvis-camera <state>` (`PairingCameraState`): how the camera of the pairing scanner
    /// stands. The playground never opens one; without this there is none.
    var camera = PairingCameraState.missing

    init(arguments: [String]) {
        guard arguments.contains("-jarvis-playground") else { return }
        isPictured = arguments.contains("-jarvis-gallery")
        regularTabs = arguments.contains("-jarvis-regular-tabs")
        seedExamples = arguments.contains("-jarvis-seed-examples")
        seedLongTexts = arguments.contains("-jarvis-seed-long-texts")
        seedHeavy = arguments.contains("-jarvis-seed-heavy")
        seedDamagedRules = arguments.contains("-jarvis-seed-damaged-rules")
        seedUnreadableRules = arguments.contains("-jarvis-seed-unreadable-rules")
        seedUnreadableMemory = arguments.contains("-jarvis-seed-unreadable-memory")
        demoSlow = arguments.contains("-jarvis-demo-slow")
        demoStaysLocked = arguments.contains("-jarvis-demo-stays-locked")
        demoOwnerStep = arguments.contains("-jarvis-demo-owner-step")
        demoPictures = arguments.contains("-jarvis-demo-pictures")
        remoteStarts = arguments.contains("-jarvis-remote-starts")
        startsSoon = arguments.contains("-jarvis-starts-soon")
        asksLongQuestion = arguments.contains("-jarvis-ask-long-question")
        longTapGuard = arguments.contains("-jarvis-long-tap-guard")
        let (isLow, savesPower) = (arguments.contains("-jarvis-battery-low"), arguments.contains("-jarvis-low-power-mode"))
        if isLow || savesPower {
            device = DeviceState(batteryPercent: isLow ? 7 : 64, power: .battery, lowPowerMode: savesPower, freeBytes: nil, totalBytes: nil)
        }
        ownerRefuses = arguments.contains("-jarvis-owner-refuses")
        if let option = arguments.firstIndex(of: "-jarvis-camera"), arguments.indices.contains(option + 1) {
            camera = PairingCameraState(rawValue: arguments[option + 1]) ?? .missing
        }
    }

    /// Time the demo phone spends in each call.
    var demoDelay: Duration { demoSlow ? .milliseconds(1_500) : .milliseconds(350) }

    /// Lock-state polls (every 0.5 s in playground mode) before the demo phone unlocks: 12
    /// show "Unlock to continue" for about 6 s; the other never comes to an end.
    func demoLockedPolls(startsLocked: Bool) -> Int {
        demoStaysLocked ? Int.max : startsLocked ? 12 : 0
    }

    /// Seconds.
    var strayTapWait: Double { longTapGuard ? 8 : Theme.strayTapWait }

    /// Looks (every 0.5 s in playground mode, plus the demo phone's own delay) before that sheet
    /// goes: 8 show "Needs you" for about 7 s.
    var demoOwnerLooks: Int { demoOwnerStep ? 8 : 0 }

    var demoPicture: DemoPhone.Picture? { demoPictures ? DemoPagePicture.draw : nil }

    /// Writes the seeded files. Called before anything reads them.
    func seed(_ paths: JarvisPaths) {
        guard seedExamples || seedLongTexts || seedHeavy || seedDamagedRules || seedUnreadableRules
            || seedUnreadableMemory else { return }
        do {
            try FileManager.default.createDirectory(at: paths.directory, withIntermediateDirectories: true)
            if seedExamples { try ExampleData.write(to: paths) }
            if seedLongTexts { try ExampleData.writeLongTexts(to: paths) }
            if seedHeavy { try HeavyUse.write(to: paths) }
            if seedDamagedRules { try Data("{\"policy_mode\":\"no such mode\"}".utf8).write(to: paths.settings) }
            // A folder where the file should be: it is there and cannot be read.
            if seedUnreadableRules { try FileManager.default.createDirectory(at: paths.settings, withIntermediateDirectories: true) }
            if seedUnreadableMemory { try FileManager.default.createDirectory(at: paths.demoMemory, withIntermediateDirectories: true) }
        } catch {
            // Pictures of the wrong state would be worse than none.
            fatalError("the gallery's files could not be written: \(error)")
        }
    }
}

/// Draws a page of the demo phone as a photograph of it would look: its bar, rows, switch and
/// button in the system's dark colours.
enum DemoPagePicture {
    static let draw: DemoPhone.Picture = { root, size in
        let format = UIGraphicsImageRendererFormat()
        // Two pixels a point: sharp in the Live view, which is smaller than the demo phone.
        format.scale = 2
        format.opaque = true
        let bounds = CGRect(x: 0, y: 0, width: size.width, height: size.height)
        let data = UIGraphicsImageRenderer(size: bounds.size, format: format).pngData { context in
            UIColor.black.setFill()
            context.fill(bounds)
            paint(root)
        }
        return CapturedScreenshot(data: data, mimeType: "image/png", pixelWidth: UInt32(size.width * 2),
                                  pixelHeight: UInt32(size.height * 2), scale: 2)
    }

    private static func paint(_ node: UiNode) {
        let frame = CGRect(x: node.frame.x, y: node.frame.y, width: node.frame.width, height: node.frame.height)
        switch node.role {
        case .navigationBar:
            text(node.label, in: frame.insetBy(dx: 16, dy: 0), size: 28, weight: .bold)
        case .cell:
            row(frame)
        case .button where frame.width > 200:
            row(frame)
            text(node.label, in: frame.insetBy(dx: 16, dy: 0), size: 17, color: .systemRed)
        case .button:
            text(node.label.map { "‹ \($0)" }, in: frame, size: 17, color: .systemBlue)
        case .staticText:
            text(node.label, in: frame, size: 17)
        case .switch:
            // The row's name beside it, as Settings shows it.
            text(node.label, in: CGRect(x: 32, y: frame.minY, width: 200, height: frame.height), size: 17)
            let on = node.value == "1"
            (on ? UIColor.systemGreen : UIColor.darkGray).setFill()
            UIBezierPath(roundedRect: frame, cornerRadius: frame.height / 2).fill()
            UIColor.white.setFill()
            let knob = frame.height - 4
            UIBezierPath(ovalIn: CGRect(x: on ? frame.maxX - knob - 2 : frame.minX + 2, y: frame.minY + 2, width: knob, height: knob)).fill()
        default:
            break
        }
        for child in node.children { paint(child) }
    }

    private static func row(_ frame: CGRect) {
        UIColor(white: 0.11, alpha: 1).setFill()
        UIBezierPath(roundedRect: frame, cornerRadius: 10).fill()
    }

    /// One line, centred in height.
    private static func text(_ string: String?, in frame: CGRect, size: CGFloat, weight: UIFont.Weight = .regular, color: UIColor = .white) {
        guard let string else { return }
        let font = UIFont.systemFont(ofSize: size, weight: weight)
        let line = CGRect(x: frame.minX, y: frame.midY - font.lineHeight / 2, width: frame.width, height: font.lineHeight)
        (string as NSString).draw(in: line, withAttributes: [.font: font, .foregroundColor: color])
    }
}
